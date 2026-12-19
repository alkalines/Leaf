//! Platform and panel service audit capture.

use std::sync::Arc;

use app_platform::{PanelPorts, PanelService, PlatformService};
use base64::Engine as _;
use domain_audit::{
    AuditContract, AuditEntry, AuditEvent, AuditOutcome, AuditQuery, AuditScope, SubjectType,
};
use domain_media::fakes::{InMemoryIsoRepository, InMemoryTemplateRepository};
use domain_networking::fakes::InMemoryIpPoolRepository;
use domain_nodes::fakes::{FakeNodeGateway, InMemoryNodeRepository};
use domain_platform::UpdateManifest;
use domain_platform::host_ports::{
    FakeCertificateIssuer, FakeDatabaseMaintenance, FakePanelHost, FakeUpdateSource,
};
use domain_platform::ports::{
    InMemoryApiCredentialRepository, InMemoryBaremetalRepository, InMemoryEmailTemplateRepository,
    InMemoryHighAvailabilityRepository, InMemoryHookRepository, InMemoryImportSourceRepository,
    InMemoryLoadBalancerRepository, InMemoryNodeGroupRepository, InMemoryNoticeRepository,
    InMemoryPanelSettingsRepository, InMemoryPassthroughDeviceRepository, InMemoryRecipeRepository,
    InMemoryUserPlanRepository, InMemoryVpsPlanRepository,
};
use domain_servers::fakes::InMemoryServerRepository;
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository as _};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::{FixedClock, RecordingMailer, ReverseCipher};
use leaf_kernel::id::{NodeId, UserId};
use serde_json::json;

const UPDATE_KEY: &str = "test-update-key";

fn at(seconds: i64) -> jiff::Timestamp {
    jiff::Timestamp::from_second(seconds).expect("valid timestamp")
}

struct PanelFixture {
    service: PanelService,
    contract: AuditContract,
    updates: Arc<FakeUpdateSource>,
    users: Arc<InMemoryUserRepository>,
}

fn panel_fixture() -> PanelFixture {
    let contract = domain_audit::fakes::in_memory_contract();
    let updates = Arc::new(FakeUpdateSource::default());
    let users = Arc::new(InMemoryUserRepository::default());
    let service = PanelService::new(PanelPorts {
        host: Arc::new(FakePanelHost::default()),
        updates: updates.clone(),
        certificates: Arc::new(FakeCertificateIssuer),
        database: Arc::new(FakeDatabaseMaintenance::default()),
        cipher: Arc::new(ReverseCipher),
        clock: Arc::new(FixedClock::new(at(1000))),
        mailer: Arc::new(RecordingMailer::default()),
        users: users.clone(),
        nodes: Arc::new(InMemoryNodeRepository::default()),
        templates: Arc::new(InMemoryTemplateRepository::default()),
        isos: Arc::new(InMemoryIsoRepository::default()),
        ip_pools: Arc::new(InMemoryIpPoolRepository::default()),
        archives: Arc::new(leaf_kernel::fakes::InMemoryArchiveStore::default()),
        settings: Arc::new(InMemoryPanelSettingsRepository::default()),
        email_templates: Arc::new(InMemoryEmailTemplateRepository::default()),
        servers: Arc::new(InMemoryServerRepository::default()),
        update_key: UPDATE_KEY.to_owned(),
        mail_overrides: std::collections::BTreeMap::new(),
        audit: contract.sink.clone(),
    });
    PanelFixture {
        service,
        contract,
        updates,
        users,
    }
}

struct PlatformFixture {
    service: PlatformService,
    contract: AuditContract,
}

fn platform_fixture() -> PlatformFixture {
    let contract = domain_audit::fakes::in_memory_contract();
    let service = PlatformService::new(
        Arc::new(InMemoryVpsPlanRepository::default()),
        Arc::new(InMemoryUserPlanRepository::default()),
        Arc::new(InMemoryApiCredentialRepository::default()),
        Arc::new(InMemoryNodeGroupRepository::default()),
        Arc::new(InMemoryImportSourceRepository::default()),
        Arc::new(InMemoryBaremetalRepository::default()),
        Arc::new(InMemoryLoadBalancerRepository::default()),
        Arc::new(InMemoryPassthroughDeviceRepository::default()),
        Arc::new(InMemoryNoticeRepository::default()),
        Arc::new(InMemoryEmailTemplateRepository::default()),
        Arc::new(InMemoryRecipeRepository::default()),
        Arc::new(InMemoryPanelSettingsRepository::default()),
        Arc::new(InMemoryHookRepository::default()),
        Arc::new(InMemoryHighAvailabilityRepository::default()),
        Arc::new(InMemoryServerRepository::default()),
        Arc::new(FakeNodeGateway::answering_for(NodeId::new())),
        contract.sink.clone(),
    );
    PlatformFixture { service, contract }
}

async fn audit_entries(contract: &AuditContract) -> Vec<AuditEntry> {
    contract
        .repository
        .query(
            &AuditQuery::new(),
            &AuditScope::Global {
                allowed_nodes: None,
            },
        )
        .await
        .expect("audit query")
        .into_entries()
}

#[tokio::test]
async fn hostname_change_records_actor_subject_and_previous_value_and_unchanged_save_is_silent() {
    let fixture = panel_fixture();
    let actor = UserId::new();

    fixture
        .service
        .set_panel_hostname(actor, "panel.example.test".to_owned())
        .await
        .expect("hostname saved");

    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::AdminHostnameChanged);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor().user_id(), Some(actor));
    assert!(entry.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::PanelSetting && subject.id() == "panel.hostname"
    }));
    let change = entry
        .changes()
        .iter()
        .find(|change| change.field() == "hostname")
        .expect("hostname change");
    assert_eq!(change.previous(), Some(&json!("panel.local")));
    assert_eq!(change.current(), Some(&json!("panel.example.test")));

    fixture
        .service
        .set_panel_hostname(actor, "panel.example.test".to_owned())
        .await
        .expect("unchanged save");
    assert_eq!(audit_entries(&fixture.contract).await.len(), 1);
}

#[tokio::test]
async fn applying_an_update_records_success_and_failure() {
    let fixture = panel_fixture();
    let actor = UserId::new();
    let payload = base64::engine::general_purpose::STANDARD
        .decode("H4sIAAAAAAAACgtzDQr29PdjoCUwMDAwMDMxAdMGBgboNEgWiQ0SNzcwNGRQMGCgAygtLkksYjCgi12DEFjqWepZcg20K0bBKBgFo2AUMNAZAABHB5ucAAgAAA==")
        .expect("a valid update archive");
    let manifest = UpdateManifest::sign("9.9.9".to_owned(), payload, UPDATE_KEY);
    fixture.updates.set(Some(manifest));

    let version = fixture
        .service
        .apply_update(actor, domain_platform::UpdateRequest::default())
        .await
        .expect("update applied");
    assert_eq!(version, "9.9.9");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let applied = &entries[0];
    assert_eq!(applied.event(), AuditEvent::AdminUpdateApplied);
    assert_eq!(applied.outcome(), AuditOutcome::Success);
    assert_eq!(applied.actor().user_id(), Some(actor));
    assert!(applied.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::PanelSetting && subject.id() == "panel.version"
    }));
    let change = applied
        .changes()
        .iter()
        .find(|change| change.field() == "version")
        .expect("version change");
    assert_eq!(change.previous(), Some(&json!(env!("CARGO_PKG_VERSION"))));
    assert_eq!(change.current(), Some(&json!("9.9.9")));

    fixture.updates.set(Some(UpdateManifest {
        version: "9.9.10".to_owned(),
        checksum: String::new(),
        signature: "bad".to_owned(),
        payload: b"payload".to_vec(),
    }));
    let error = fixture
        .service
        .apply_update(actor, domain_platform::UpdateRequest::default())
        .await
        .expect_err("signature refused");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let failed = entries
        .iter()
        .find(|entry| {
            entry.event() == AuditEvent::AdminUpdateApplied
                && entry.outcome() == AuditOutcome::Failure
        })
        .expect("failure entry");
    assert_eq!(failed.actor().user_id(), Some(actor));
    assert_eq!(failed.properties().get("version"), Some(&json!("9.9.10")));
    let reason = failed
        .properties()
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .expect("failure reason");
    assert!(reason.contains("signature"), "{reason}");
}

#[tokio::test]
async fn support_access_grant_and_revoke_record_actions() {
    let fixture = panel_fixture();
    let actor = UserId::new();

    fixture
        .service
        .grant_support_access(actor, 2)
        .await
        .expect("granted");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let granted = &entries[0];
    assert_eq!(granted.event(), AuditEvent::AdminSupportAccessGranted);
    assert_eq!(granted.outcome(), AuditOutcome::Success);
    assert_eq!(granted.actor().user_id(), Some(actor));
    assert!(granted.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::PanelSetting && subject.id() == "panel.support_access"
    }));
    assert_eq!(granted.properties().get("hours"), Some(&json!(2)));
    let expires = granted
        .changes()
        .iter()
        .find(|change| change.field() == "expires_at")
        .expect("expiry change");
    assert_eq!(expires.previous(), None);
    assert!(expires.current().is_some());

    fixture
        .service
        .revoke_support_access(actor)
        .await
        .expect("revoked");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let revoked = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::AdminSupportAccessRevoked)
        .expect("revoked entry");
    assert_eq!(revoked.outcome(), AuditOutcome::Success);
    assert_eq!(revoked.actor().user_id(), Some(actor));
    let change = revoked
        .changes()
        .iter()
        .find(|change| change.field() == "revoked")
        .expect("revoked change");
    assert_eq!(change.previous(), Some(&json!(false)));
    assert_eq!(change.current(), Some(&json!(true)));
}

#[tokio::test]
async fn database_tools_and_mail_record_actions() {
    let fixture = panel_fixture();
    let actor = UserId::new();

    fixture
        .service
        .backup_database(actor)
        .await
        .expect("backup");
    fixture
        .service
        .restore_database(actor, vec![1, 2, 3], true)
        .await
        .expect("restore");
    fixture
        .service
        .repair_database(actor)
        .await
        .expect("repair");

    let user = User::new(
        UserId::new(),
        "user@example.test".parse::<Email>().expect("email"),
        PasswordHash::from_encoded("$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$ZGlnZXN0").expect("hash"),
        false,
    );
    fixture.users.create(&user).await.expect("user stored");
    fixture
        .service
        .send_mail(
            actor,
            Some(user.id()),
            "Maintenance".to_owned(),
            "The panel restarts tonight.".to_owned(),
        )
        .await
        .expect("mail sent");

    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 4);
    let backed_up = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::AdminDatabaseBackedUp)
        .expect("backup entry");
    assert_eq!(backed_up.actor().user_id(), Some(actor));
    assert!(
        backed_up
            .subjects()
            .iter()
            .any(|subject| { subject.kind() == SubjectType::Database && subject.id() == "panel" })
    );
    let restored = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::AdminDatabaseRestored)
        .expect("restore entry");
    assert_eq!(restored.properties().get("bytes"), Some(&json!(3)));
    let repaired = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::AdminDatabaseRepaired)
        .expect("repair entry");
    assert_eq!(
        repaired.properties().get("result"),
        Some(&json!("repair completed"))
    );
    let mail = entries
        .iter()
        .find(|entry| entry.event() == AuditEvent::AdminMailSent)
        .expect("mail entry");
    assert_eq!(mail.outcome(), AuditOutcome::Success);
    assert_eq!(mail.actor().user_id(), Some(actor));
    assert!(mail.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::User && subject.id() == user.id().to_string()
    }));
    assert_eq!(mail.properties().get("recipients"), Some(&json!(1)));
    assert_eq!(
        mail.properties().get("subject"),
        Some(&json!("Maintenance"))
    );
}

#[tokio::test]
async fn saving_a_setting_records_previous_and_new_values_and_unchanged_save_is_silent() {
    let fixture = platform_fixture();
    let actor = UserId::new();

    fixture
        .service
        .save_setting(actor, "branding.name".to_owned(), "Leaf".to_owned(), false)
        .await
        .expect("saved");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let saved = &entries[0];
    assert_eq!(saved.event(), AuditEvent::AdminSettingsUpdated);
    assert_eq!(saved.outcome(), AuditOutcome::Success);
    assert_eq!(saved.actor().user_id(), Some(actor));
    assert!(saved.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::PanelSetting && subject.id() == "branding.name"
    }));
    let value = saved
        .changes()
        .iter()
        .find(|change| change.field() == "value")
        .expect("value change");
    assert_eq!(value.previous(), None);
    assert_eq!(value.current(), Some(&json!("Leaf")));

    fixture
        .service
        .save_setting(actor, "branding.name".to_owned(), "Leaf".to_owned(), false)
        .await
        .expect("unchanged save");
    assert_eq!(audit_entries(&fixture.contract).await.len(), 1);

    fixture
        .service
        .save_setting(
            actor,
            "branding.name".to_owned(),
            "Leaf Panel".to_owned(),
            false,
        )
        .await
        .expect("updated");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 2);
    let updated = &entries[0];
    let value = updated
        .changes()
        .iter()
        .find(|change| change.field() == "value")
        .expect("value change");
    assert_eq!(value.previous(), Some(&json!("Leaf")));
    assert_eq!(value.current(), Some(&json!("Leaf Panel")));
}

#[tokio::test]
async fn maintenance_toggle_records_settings_update_and_unchanged_toggle_is_silent() {
    let fixture = platform_fixture();
    let actor = UserId::new();

    fixture
        .service
        .set_maintenance(actor, true)
        .await
        .expect("maintenance enabled");
    let entries = audit_entries(&fixture.contract).await;
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.event(), AuditEvent::AdminSettingsUpdated);
    assert_eq!(entry.outcome(), AuditOutcome::Success);
    assert_eq!(entry.actor().user_id(), Some(actor));
    assert!(entry.subjects().iter().any(|subject| {
        subject.kind() == SubjectType::PanelSetting && subject.id() == "panel.maintenance"
    }));
    let change = entry
        .changes()
        .iter()
        .find(|change| change.field() == "value")
        .expect("value change");
    assert_eq!(change.previous(), Some(&json!(false)));
    assert_eq!(change.current(), Some(&json!(true)));

    fixture
        .service
        .set_maintenance(actor, true)
        .await
        .expect("unchanged toggle");
    assert_eq!(audit_entries(&fixture.contract).await.len(), 1);
}
