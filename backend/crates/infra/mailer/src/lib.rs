//! Email delivery for password resets, verification links, and two-factor
//! codes.

use app_auth::Mailer;
use leaf_config::MailConfig;
use leaf_kernel::error::DomainError;
use lettre::message::{Mailbox, Message};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// Sends panel email through the configured SMTP relay.
///
/// When no relay is configured the messages are logged at info level instead
/// of failing, so a development panel works without a mail server.
#[derive(Debug, Clone)]
pub struct SmtpMailer {
    config: MailConfig,
    transport: Option<AsyncSmtpTransport<Tokio1Executor>>,
}

impl SmtpMailer {
    /// Build the mailer from the panel configuration.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::Validation`] when the configured from-address or
    /// relay URL cannot be parsed.
    pub fn from_config(config: MailConfig) -> Result<Self, DomainError> {
        let transport = if config.smtp_url.trim().is_empty() {
            None
        } else {
            let mut builder = AsyncSmtpTransport::<Tokio1Executor>::from_url(&config.smtp_url)
                .map_err(|error| DomainError::validation("mail.smtp_url", error.to_string()))?;
            if !config.username.is_empty() {
                builder = builder.credentials(Credentials::new(
                    config.username.clone(),
                    config.password.clone(),
                ));
            }

            Some(builder.build())
        };

        Ok(Self { config, transport })
    }

    fn send(&self, to: &str, subject: &str, body: &str) -> Result<(), DomainError> {
        let from: Mailbox =
            self.config
                .from
                .parse()
                .map_err(|error: lettre::address::AddressError| {
                    DomainError::validation("mail.from", error.to_string())
                })?;
        let recipient: Mailbox = to.parse().map_err(|error: lettre::address::AddressError| {
            DomainError::validation("mail.to", error.to_string())
        })?;

        let message = Message::builder()
            .from(from)
            .to(recipient)
            .subject(subject)
            .body(body.to_owned())
            .map_err(|error| DomainError::unavailable(format!("mail: {error}")))?;

        let Some(transport) = &self.transport else {
            tracing::info!(to, subject, "mail relay not configured; message logged");
            return Ok(());
        };

        let transport = transport.clone();
        // The port is synchronous, so the send runs on the blocking pool; the
        // request path only waits for the outcome.
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(transport.send(message))
        })
        .map_err(|error| DomainError::unavailable(format!("mail: {error}")))?;

        Ok(())
    }
}

impl Mailer for SmtpMailer {
    fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError> {
        let link = format!(
            "{}/reset-password?token={token}",
            self.config.public_url.trim_end_matches('/')
        );
        self.send(
            to,
            "Reset your password",
            &format!("Use this link to reset your password: {link}"),
        )
    }

    fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        let link = format!(
            "{}/verify-email?token={token}",
            self.config.public_url.trim_end_matches('/')
        );
        self.send(
            to,
            "Verify your email",
            &format!("Use this link to verify your email: {link}"),
        )
    }

    fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
        self.send(
            to,
            "Your sign-in code",
            &format!("Your two-factor sign-in code is {code}."),
        )
    }
}
