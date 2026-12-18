//! Email delivery for password resets, verification links, and two-factor
//! codes, rendered through the editable email templates.

use std::collections::BTreeMap;
use std::sync::Arc;

use app_auth::Mailer;
use async_trait::async_trait;
use domain_platform::{EmailTemplateKind, EmailTemplateRepository, RenderedEmail};
use leaf_config::MailConfig;
use leaf_kernel::error::DomainError;
use lettre::message::{Mailbox, Message};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// Sends panel email through the configured SMTP relay.
///
/// When no relay is configured the messages are logged at info level instead
/// of failing, so a development panel works without a mail server.
#[derive(Clone)]
pub struct SmtpMailer {
    config: MailConfig,
    transport: Option<AsyncSmtpTransport<Tokio1Executor>>,
    templates: Option<Arc<dyn EmailTemplateRepository>>,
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

        Ok(Self {
            config,
            transport,
            templates: None,
        })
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

    fn public_url(&self, path: &str, token: &str) -> String {
        format!(
            "{}/{path}?token={token}",
            self.config.public_url.trim_end_matches('/')
        )
    }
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
        self.send(to, &rendered.subject, &rendered.body)
    }

    async fn send_email_verification(&self, to: &str, token: &str) -> Result<(), DomainError> {
        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), token.to_owned());
        variables.insert("link".to_owned(), self.public_url("verify-email", token));
        let rendered = self
            .render(EmailTemplateKind::EmailVerification, variables)
            .await?;
        self.send(to, &rendered.subject, &rendered.body)
    }

    async fn send_two_factor_code(&self, to: &str, code: &str) -> Result<(), DomainError> {
        let mut variables = BTreeMap::new();
        variables.insert("code".to_owned(), code.to_owned());
        let rendered = self
            .render(EmailTemplateKind::TwoFactorCode, variables)
            .await?;
        self.send(to, &rendered.subject, &rendered.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain_platform::ports::InMemoryEmailTemplateRepository;
    use domain_platform::{EmailTemplate, EmailTemplateId};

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
        let mailer = SmtpMailer::from_config(MailConfig::default())
            .expect("config")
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
}
