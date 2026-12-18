//! Email delivery for password resets, verification links, and two-factor
//! codes, rendered through the editable email templates.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_auth::Mailer;
use async_trait::async_trait;
use domain_platform::{
    EmailSettings, EmailTemplateKind, EmailTemplateRepository, MailTransport,
    PanelSettingsRepository, RenderedEmail,
};
use leaf_config::MailConfig;
use leaf_kernel::cipher::SecretCipher;
use leaf_kernel::error::DomainError;
use lettre::message::{Mailbox, Message, header};
use lettre::transport::sendmail::AsyncSendmailTransport;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// Sends panel email through the configured SMTP relay.
///
/// The stored panel email settings take precedence; when none are saved the
/// mailer falls back to the process configuration, logging messages when no
/// relay is configured.
#[derive(Clone)]
pub struct SmtpMailer {
    config: MailConfig,
    settings: Arc<dyn PanelSettingsRepository>,
    cipher: Arc<dyn SecretCipher>,
    overrides: BTreeMap<String, String>,
    templates: Option<Arc<dyn EmailTemplateRepository>>,
}

impl SmtpMailer {
    /// Build the mailer over the panel settings repository and secret cipher.
    #[must_use]
    pub fn new(
        config: MailConfig,
        settings: Arc<dyn PanelSettingsRepository>,
        cipher: Arc<dyn SecretCipher>,
    ) -> Self {
        Self {
            config,
            settings,
            cipher,
            overrides: BTreeMap::new(),
            templates: None,
        }
    }

    /// Apply process-environment overrides for `mail.*` settings.
    #[must_use]
    pub fn with_overrides(mut self, overrides: BTreeMap<String, String>) -> Self {
        self.overrides = overrides;
        self
    }

    /// Render account emails through the stored templates.
    #[must_use]
    pub fn with_templates(mut self, templates: Arc<dyn EmailTemplateRepository>) -> Self {
        self.templates = Some(templates);
        self
    }

    async fn render(
        &self,
        kind: EmailTemplateKind,
        variables: BTreeMap<String, String>,
    ) -> Result<RenderedEmail, DomainError> {
        let template = match &self.templates {
            Some(templates) => templates
                .list()
                .await?
                .into_iter()
                .find(|template| template.kind() == kind),
            None => None,
        };
        let template = match template {
            Some(template) => template,
            None => kind.default_template()?,
        };
        Ok(template.render(&variables))
    }

    async fn send(&self, to: &str, subject: &str, body: &str) -> Result<(), DomainError> {
        if let Some(stored) = self.settings.load_email_settings().await? {
            let settings = stored.apply_overrides(&self.overrides)?;
            return self.send_with_settings(&settings, to, subject, body).await;
        }
        self.send_with_config(to, subject, body).await
    }

    async fn send_with_settings(
        &self,
        settings: &EmailSettings,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<(), DomainError> {
        let message = build_message(settings.from_address(), to, subject, body)?;
        match settings.transport() {
            MailTransport::Local => match AsyncSendmailTransport::<Tokio1Executor>::new()
                .send(message)
                .await
            {
                Ok(()) => Ok(()),
                Err(error) => Err(DomainError::unavailable(format!("sendmail: {error}"))),
            },
            MailTransport::Smtp => {
                let transport = smtp_transport(settings, self.cipher.as_ref())?;
                match transport.send(message).await {
                    Ok(_response) => Ok(()),
                    Err(error) => Err(DomainError::unavailable(format!("smtp: {error}"))),
                }
            }
        }
    }

    async fn send_with_config(
        &self,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<(), DomainError> {
        let message = build_message(&self.config.from, to, subject, body)?;
        if self.config.smtp_url.trim().is_empty() {
            tracing::info!(to, subject, "mail relay not configured; message logged");
            return Ok(());
        }
        let mut builder = AsyncSmtpTransport::<Tokio1Executor>::from_url(&self.config.smtp_url)
            .map_err(|error| DomainError::validation("mail.smtp_url", error.to_string()))?;
        if !self.config.username.is_empty() {
            builder = builder.credentials(Credentials::new(
                self.config.username.clone(),
                self.config.password.clone(),
            ));
        }
        match builder.build().send(message).await {
            Ok(_response) => Ok(()),
            Err(error) => Err(DomainError::unavailable(format!("smtp: {error}"))),
        }
    }

    fn public_url(&self, path: &str, token: &str) -> String {
        format!(
            "{}/{path}?token={token}",
            self.config.public_url.trim_end_matches('/')
        )
    }
}

fn build_message(from: &str, to: &str, subject: &str, body: &str) -> Result<Message, DomainError> {
    let from: Mailbox = from
        .parse()
        .map_err(|error: lettre::address::AddressError| {
            DomainError::validation("mail.from", error.to_string())
        })?;
    let recipient: Mailbox = to.parse().map_err(|error: lettre::address::AddressError| {
        DomainError::validation("mail.to", error.to_string())
    })?;
    Message::builder()
        .from(from)
        .to(recipient)
        .subject(subject)
        .header(header::ContentType::TEXT_PLAIN)
        .body(body.to_owned())
        .map_err(|error| DomainError::unavailable(format!("mail: {error}")))
}

fn smtp_transport(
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
        builder = builder.credentials(Credentials::new(settings.username().to_owned(), password));
    }
    Ok(builder.build())
}

#[async_trait]
impl Mailer for SmtpMailer {
    async fn send_password_reset(&self, to: &str, token: &str) -> Result<(), DomainError> {
        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), token.to_owned());
        variables.insert("link".to_owned(), self.public_url("reset-password", token));
        let rendered = self
            .render(EmailTemplateKind::PasswordReset, variables)
            .await?;
        self.send(to, &rendered.subject, &rendered.body).await
    }

    async fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), token.to_owned());
        variables.insert("link".to_owned(), self.public_url("verify-email", token));
        let rendered = self
            .render(EmailTemplateKind::EmailVerification, variables)
            .await?;
        self.send(to, &rendered.subject, &rendered.body).await
    }

    async fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), code.to_owned());
        let rendered = self
            .render(EmailTemplateKind::TwoFactorCode, variables)
            .await?;
        self.send(to, &rendered.subject, &rendered.body).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_platform::ports::{
        InMemoryEmailTemplateRepository, InMemoryPanelSettingsRepository,
    };
    use domain_platform::{EmailTemplate, EmailTemplateId};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;
    use tokio::sync::mpsc;

    struct PlainCipher;

    impl SecretCipher for PlainCipher {
        fn encrypt(&self, plaintext: &str) -> Result<String, DomainError> {
            Ok(plaintext.to_owned())
        }

        fn decrypt(&self, ciphertext: &str) -> Result<String, DomainError> {
            Ok(ciphertext.to_owned())
        }
    }

    struct CapturedSmtp {
        port: u16,
        messages: mpsc::UnboundedReceiver<String>,
        task: tokio::task::JoinHandle<()>,
    }

    impl CapturedSmtp {
        async fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("binds");
            let port = listener.local_addr().expect("an address").port();
            let (sender, messages) = mpsc::unbounded_channel();
            let task = tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let sender = sender.clone();
                    tokio::spawn(async move {
                        let _ = serve_smtp(stream, sender).await;
                    });
                }
            });
            Self {
                port,
                messages,
                task,
            }
        }

        async fn next_message(&mut self) -> String {
            tokio::time::timeout(std::time::Duration::from_secs(5), self.messages.recv())
                .await
                .expect("the message arrives")
                .expect("the server keeps delivering")
        }
    }

    impl Drop for CapturedSmtp {
        fn drop(&mut self) {
            self.task.abort();
        }
    }

    async fn serve_smtp(
        stream: tokio::net::TcpStream,
        messages: mpsc::UnboundedSender<String>,
    ) -> std::io::Result<()> {
        let (read_half, mut write_half) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        write_half.write_all(b"220 test SMTP ready\r\n").await?;
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).await? == 0 {
                return Ok(());
            }
            let command = line.trim_end().to_ascii_uppercase();
            if command.starts_with("EHLO")
                || command.starts_with("HELO")
                || command.starts_with("MAIL FROM")
                || command.starts_with("RCPT TO")
                || command == "RSET"
            {
                write_half.write_all(b"250 OK\r\n").await?;
            } else if command == "DATA" {
                write_half
                    .write_all(b"354 End data with <CR><LF>.<CR><LF>\r\n")
                    .await?;
                let mut message = String::new();
                loop {
                    let mut data_line = String::new();
                    if reader.read_line(&mut data_line).await? == 0 {
                        return Ok(());
                    }
                    if data_line == ".\r\n" || data_line == ".\n" {
                        break;
                    }
                    message.push_str(&data_line);
                }
                let _ = messages.send(message);
                write_half.write_all(b"250 OK\r\n").await?;
            } else if command == "QUIT" {
                write_half.write_all(b"221 Bye\r\n").await?;
                return Ok(());
            } else {
                write_half.write_all(b"250 OK\r\n").await?;
            }
        }
    }

    fn saved_settings(port: u16) -> EmailSettings {
        EmailSettings::new(
            MailTransport::Smtp,
            "127.0.0.1".to_owned(),
            port,
            String::new(),
            "panel@example.test".to_owned(),
        )
        .expect("valid settings")
    }

    async fn account_mailer(
        port: u16,
        templates: Arc<InMemoryEmailTemplateRepository>,
    ) -> SmtpMailer {
        let settings = Arc::new(InMemoryPanelSettingsRepository::default());
        settings
            .save_email_settings(&saved_settings(port))
            .await
            .expect("settings stored");
        let config = MailConfig {
            smtp_url: "smtp://127.0.0.1:1".to_owned(),
            from: "env@example.test".to_owned(),
            public_url: "https://panel.test".to_owned(),
            ..MailConfig::default()
        };
        SmtpMailer::new(config, settings, Arc::new(PlainCipher)).with_templates(templates)
    }

    #[tokio::test]
    async fn password_reset_renders_edited_template_and_reset_restores_default() {
        let templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let mut template = EmailTemplate::new(
            EmailTemplateId::new(),
            EmailTemplateKind::PasswordReset,
            "Reset {{code}}".to_owned(),
            "Open {{link}}".to_owned(),
        )
        .expect("valid template");
        templates.create(&template).await.expect("stored");
        let settings = Arc::new(InMemoryPanelSettingsRepository::default());
        let mailer = SmtpMailer::new(MailConfig::default(), settings, Arc::new(PlainCipher))
            .with_templates(templates.clone());

        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), "tok-123".to_owned());
        variables.insert(
            "link".to_owned(),
            "https://panel.test/reset-password?token=tok-123".to_owned(),
        );
        let rendered = mailer
            .render(EmailTemplateKind::PasswordReset, variables.clone())
            .await
            .expect("renders");
        assert_eq!(rendered.subject, "Reset tok-123");
        assert_eq!(
            rendered.body,
            "Open https://panel.test/reset-password?token=tok-123"
        );

        template.reset_to_default();
        templates.update(&template).await.expect("reset");
        let rendered = mailer
            .render(EmailTemplateKind::PasswordReset, variables)
            .await
            .expect("renders");
        assert_eq!(
            rendered.subject,
            EmailTemplateKind::PasswordReset.default_subject()
        );
        assert_eq!(rendered.body, "Use code tok-123 to reset your password.");
    }

    #[tokio::test]
    async fn password_reset_uses_saved_panel_smtp_settings_and_template() {
        let mut smtp = CapturedSmtp::start().await;
        let templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let template = EmailTemplate::new(
            EmailTemplateId::new(),
            EmailTemplateKind::PasswordReset,
            "Reset {{code}}".to_owned(),
            "Open {{link}}".to_owned(),
        )
        .expect("valid template");
        templates.create(&template).await.expect("stored");
        let mailer = account_mailer(smtp.port, templates).await;

        mailer
            .send_password_reset("owner@example.test", "tok-123")
            .await
            .expect("the message sends");

        let message = smtp.next_message().await;
        assert!(message.contains("From: panel@example.test"), "{message}");
        assert!(message.contains("To: owner@example.test"), "{message}");
        assert!(message.contains("Subject: Reset tok-123"), "{message}");
        assert!(
            message.contains("Open https://panel.test/reset-password?token=tok-123"),
            "{message}"
        );
        assert!(!message.contains("env@example.test"), "{message}");
    }

    #[tokio::test]
    async fn email_verification_uses_saved_panel_smtp_settings_and_template() {
        let mut smtp = CapturedSmtp::start().await;
        let templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let template = EmailTemplate::new(
            EmailTemplateId::new(),
            EmailTemplateKind::EmailVerification,
            "Verify {{code}}".to_owned(),
            "Confirm {{link}}".to_owned(),
        )
        .expect("valid template");
        templates.create(&template).await.expect("stored");
        let mailer = account_mailer(smtp.port, templates).await;

        mailer
            .send_email_verification("owner@example.test", "verify-456")
            .await
            .expect("the message sends");

        let message = smtp.next_message().await;
        assert!(message.contains("From: panel@example.test"), "{message}");
        assert!(message.contains("Subject: Verify verify-456"), "{message}");
        assert!(
            message.contains("Confirm https://panel.test/verify-email?token=verify-456"),
            "{message}"
        );
    }

    #[tokio::test]
    async fn two_factor_code_uses_saved_panel_smtp_settings_and_template() {
        let mut smtp = CapturedSmtp::start().await;
        let templates = Arc::new(InMemoryEmailTemplateRepository::default());
        let template = EmailTemplate::new(
            EmailTemplateId::new(),
            EmailTemplateKind::TwoFactorCode,
            "Code {{code}}".to_owned(),
            "Enter {{code}} to sign in".to_owned(),
        )
        .expect("valid template");
        templates.create(&template).await.expect("stored");
        let mailer = account_mailer(smtp.port, templates).await;

        mailer
            .send_two_factor_code("owner@example.test", "654321")
            .await
            .expect("the message sends");

        let message = smtp.next_message().await;
        assert!(message.contains("From: panel@example.test"), "{message}");
        assert!(message.contains("Subject: Code 654321"), "{message}");
        assert!(message.contains("Enter 654321 to sign in"), "{message}");
    }

    #[tokio::test]
    async fn account_email_falls_back_to_process_config_without_saved_settings() {
        let mut smtp = CapturedSmtp::start().await;
        let settings = Arc::new(InMemoryPanelSettingsRepository::default());
        let config = MailConfig {
            smtp_url: format!("smtp://127.0.0.1:{}", smtp.port),
            from: "fallback@example.test".to_owned(),
            public_url: "https://fallback.test".to_owned(),
            ..MailConfig::default()
        };
        let mailer = SmtpMailer::new(config, settings, Arc::new(PlainCipher));

        mailer
            .send_password_reset("owner@example.test", "tok-789")
            .await
            .expect("the fallback sends");

        let message = smtp.next_message().await;
        assert!(message.contains("From: fallback@example.test"), "{message}");
        assert!(message.contains("tok-789"), "{message}");
    }

    #[tokio::test]
    async fn account_email_without_saved_or_process_relay_is_logged_not_failed() {
        let settings = Arc::new(InMemoryPanelSettingsRepository::default());
        let mailer = SmtpMailer::new(MailConfig::default(), settings, Arc::new(PlainCipher));
        mailer
            .send_two_factor_code("owner@example.test", "123456")
            .await
            .expect("a development panel still answers");
    }
}
