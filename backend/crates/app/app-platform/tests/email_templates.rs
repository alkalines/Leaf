//! Default email template seeding.

use std::sync::Arc;

use app_platform::ensure_default_email_templates;
use domain_platform::ports::InMemoryEmailTemplateRepository;
use domain_platform::{EmailTemplateKind, EmailTemplateRepository as _};

#[tokio::test]
async fn default_templates_are_seeded_once_for_every_kind() {
    let templates = Arc::new(InMemoryEmailTemplateRepository::default());
    let seeded = ensure_default_email_templates(templates.as_ref())
        .await
        .expect("templates seed");
    assert_eq!(seeded.len(), EmailTemplateKind::all().len());
    let again = ensure_default_email_templates(templates.as_ref())
        .await
        .expect("seeding is idempotent");
    assert_eq!(again.len(), seeded.len());
    assert_eq!(
        templates.list().await.expect("templates list").len(),
        EmailTemplateKind::all().len()
    );
}
