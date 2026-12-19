//! Outgoing mail through SMTP or the local sendmail binary.

use std::collections::BTreeMap;
use std::sync::Arc;

use domain_platform::{EmailSettings, MailTransport, PanelSettingsRepository};
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::error::DomainError;
use leaf_kernel::mail::{Mailer, OutgoingMail};
use lettre::Tokio1Executor;
use lettre::message::{Message, header};
use lettre::transport::AsyncTransport;
use lettre::transport::sendmail::AsyncSendmailTransport;
use lettre::transport::smtp::AsyncSmtpTransport;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};

/// Delivers mail with the configured transport, decrypting credentials only
/// when a connection is opened.
pub struct SmtpMailer {
    settings: Arc<dyn PanelSettingsRepository>,
    cipher: Arc<dyn SecretCipher>,
    overrides: BTreeMap<String, String>,
}

impl SmtpMailer {
    /// Build the mailer over the settings repository and the secret cipher.
    #[must_use]
    pub fn new(settings: Arc<dyn PanelSettingsRepository>, cipher: Arc<dyn SecretCipher>) -> Self {
        Self {
            settings,
            cipher,
            overrides: BTreeMap::new(),
        }
    }

    /// Apply process-environment overrides for `mail.*` settings.
    #[must_use]
    pub fn with_overrides(mut self, overrides: BTreeMap<String, String>) -> Self {
        self.overrides = overrides;
        self
    }

    fn message(settings: &EmailSettings, mail: &OutgoingMail) -> Result<Message, DomainError> {
        let from = settings
            .from_address()
            .parse()
            .map_err(|_| DomainError::validation("from_address", "not a mailbox"))?;
        let to = mail
            .to
            .parse()
            .map_err(|_| DomainError::validation("to", "not a mailbox"))?;
        Message::builder()
            .from(from)
            .to(to)
            .subject(mail.subject.clone())
            .header(header::ContentType::TEXT_PLAIN)
            .body(mail.body.clone())
            .map_err(|error| DomainError::validation("mail", error.to_string()))
    }

    fn smtp(
        settings: &EmailSettings,
        cipher: &dyn SecretCipher,
    ) -> Result<AsyncSmtpTransport<Tokio1Executor>, DomainError> {
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(settings.host())
            .port(settings.port());
        if settings.port() == 465 {
            let tls = TlsParameters::new(settings.host().to_owned())
                .map_err(|error| DomainError::validation("host", error.to_string()))?;
            builder = builder.tls(Tls::Wrapper(tls));
        } else if settings.port() == 587 {
            let tls = TlsParameters::new(settings.host().to_owned())
                .map_err(|error| DomainError::validation("host", error.to_string()))?;
            builder = builder.tls(Tls::Required(tls));
        } else {
            builder = builder.tls(Tls::None);
        }
        if !settings.username().trim().is_empty() {
            let password = match settings.password_ciphertext() {
                Some(ciphertext) => cipher.decrypt(ciphertext)?,
                None => String::new(),
            };
            builder =
                builder.credentials(Credentials::new(settings.username().to_owned(), password));
        }
        Ok(builder.build())
    }
}

#[async_trait::async_trait]
impl Mailer for SmtpMailer {
    async fn send(&self, mail: &OutgoingMail) -> Result<(), DomainError> {
        let stored = self
            .settings
            .load_email_settings()
            .await?
            .ok_or_else(|| DomainError::not_found("email settings"))?;
        let settings = stored.apply_overrides(&self.overrides)?;
        let message = Self::message(&settings, mail)?;
        match settings.transport() {
            MailTransport::Local => match AsyncSendmailTransport::<Tokio1Executor>::new()
                .send(message)
                .await
            {
                Ok(()) => Ok(()),
                Err(error) => Err(DomainError::unavailable(format!("sendmail: {error}"))),
            },
            MailTransport::Smtp => {
                let transport = Self::smtp(&settings, self.cipher.as_ref())?;
                match transport.send(message).await {
                    Ok(_response) => Ok(()),
                    Err(error) => Err(DomainError::unavailable(format!("smtp: {error}"))),
                }
            }
        }
    }
}
