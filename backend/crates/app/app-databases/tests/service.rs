//! Service tests for database hosts and server databases over the in-memory
//! repositories and the fake remote host.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use app_databases::{DatabaseService, NewDatabaseHost, NewServerDatabase, UpdateDatabaseHost};
use domain_audit::{
    ActivityDraft, ActivityEntry, AuditDraft, AuditEntry, AuditSink, AuditSubject,
    AuditTransaction, FieldChange,
};
use domain_databases::fakes::{
    FakeDatabaseHost, InMemoryDatabaseHostRepository, InMemoryServerDatabaseRepository,
};
use domain_databases::{DatabaseHostRepository, ServerDatabaseRepository};
use domain_servers::fakes::InMemoryServerRepository;
use domain_servers::{
    FeatureLimits, Server, ServerKind, ServerOwner, ServerRepository, ServerSpec,
};
use leaf_kernel::error::DomainError;
use leaf_kernel::fakes::ReverseCipher;
use leaf_kernel::id::{NodeId, ServerId, UserId};

#[derive(Debug, Clone)]
struct Recorded {
    event: String,
    actor: Option<UserId>,
    subjects: Vec<AuditSubject>,
    changes: Vec<FieldChange>,
}

#[derive(Default)]
struct RecordingActivity {
    contract: Option<domain_audit::AuditContract>,
    drafts: Mutex<Vec<Recorded>>,
}

impl RecordingActivity {
    fn new() -> Self {
        Self {
            contract: Some(domain_audit::fakes::in_memory_contract()),
            drafts: Mutex::new(Vec::new()),
        }
    }

    fn events(&self) -> Vec<String> {
        self.drafts
            .lock()
            .expect("lock")
            .iter()
            .map(|draft| draft.event.clone())
            .collect()
    }

    fn record_audit(&self, draft: &AuditDraft) {
        self.drafts.lock().expect("lock").push(Recorded {
            event: draft.event().as_str().to_owned(),
            actor: draft.actor().user_id(),
            subjects: draft.subjects().to_vec(),
            changes: draft.changes().to_vec(),
        });
    }

    fn record_activity(&self, draft: &ActivityDraft) {
        self.drafts.lock().expect("lock").push(Recorded {
            event: draft.event().as_str().to_owned(),
            actor: draft.actor().and_then(domain_audit::Actor::user_id),
            subjects: draft.subjects().to_vec(),
            changes: Vec::new(),
        });
    }
}

#[async_trait::async_trait]
impl AuditSink for RecordingActivity {
    async fn append(&self, draft: &AuditDraft) -> Result<AuditEntry, DomainError> {
        self.record_audit(draft);
        self.contract
            .as_ref()
            .expect("contract")
            .sink
            .append(draft)
            .await
    }

    async fn append_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
    ) -> Result<AuditEntry, DomainError> {
        self.record_audit(draft);
        self.contract
            .as_ref()
            .expect("contract")
            .sink
            .append_in(transaction, draft)
            .await
    }

    async fn append_with_activity(
        &self,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        self.record_audit(draft);
        if let Some(activity) = activity {
            self.record_activity(activity);
        }
        self.contract
            .as_ref()
            .expect("contract")
            .sink
            .append_with_activity(draft, activity)
            .await
    }

    async fn append_with_activity_in(
        &self,
        transaction: &mut dyn AuditTransaction,
        draft: &AuditDraft,
        activity: Option<&ActivityDraft>,
    ) -> Result<AuditEntry, DomainError> {
        self.record_audit(draft);
        if let Some(activity) = activity {
            self.record_activity(activity);
        }
        self.contract
            .as_ref()
            .expect("contract")
            .sink
            .append_with_activity_in(transaction, draft, activity)
            .await
    }

    async fn append_activity(
        &self,
        activity: &ActivityDraft,
    ) -> Result<ActivityEntry, DomainError> {
        self.record_activity(activity);
        self.contract
            .as_ref()
            .expect("contract")
            .sink
            .append_activity(activity)
            .await
    }
}

struct Fixture {
    service: DatabaseService,
    hosts: Arc<InMemoryDatabaseHostRepository>,
    databases: Arc<InMemoryServerDatabaseRepository>,
    port: Arc<FakeDatabaseHost>,
    servers: Arc<InMemoryServerRepository>,
    activity: Arc<RecordingActivity>,
}

fn fixture() -> Fixture {
    let hosts = Arc::new(InMemoryDatabaseHostRepository::default());
    let databases = Arc::new(InMemoryServerDatabaseRepository::default());
    let port = Arc::new(FakeDatabaseHost::default());
    let servers = Arc::new(InMemoryServerRepository::default());
    let activity = Arc::new(RecordingActivity::new());
    let service = DatabaseService::new(
        hosts.clone(),
        databases.clone(),
        port.clone(),
        servers.clone(),
        Arc::new(ReverseCipher),
        activity.clone(),
    );
    Fixture {
        service,
        hosts,
        databases,
        port,
        servers,
        activity,
    }
}

fn new_host(node: NodeId, max_databases: u32) -> NewDatabaseHost {
    NewDatabaseHost {
        name: "primary".to_owned(),
        hostname: "db.internal".to_owned(),
        port: 3306,
        username: "root".to_owned(),
        password: "secret".to_owned(),
        max_databases,
        nodes: vec![node],
    }
}

fn server(owner: UserId, node: NodeId, database_limit: u32) -> Server {
    let spec = ServerSpec::builder()
        .cores(1)
        .memory_mb(512)
        .disk_gb(10)
        .image("images:alpine/3.22")
        .build()
        .expect("a valid spec");
    let mut server = Server::new(
        ServerId::new(),
        ServerOwner::User(owner),
        node,
        "mine".to_owned(),
        ServerKind::Container,
        spec,
    )
    .expect("a valid server");
    server.set_feature_limits(FeatureLimits::new(database_limit, 0, 0));
    server
}

#[tokio::test]
async fn creating_a_host_encrypts_the_password_and_reports_not_full() {
    let fixture = fixture();
    let node = NodeId::new();

    let summary = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created");

    assert_eq!(summary.host.port(), 3306);
    assert_eq!(summary.host.max_databases(), 10);
    assert_eq!(summary.database_count, 0);
    assert!(!summary.full);
    assert!(summary.host.has_credentials());
    assert_ne!(summary.host.password_ciphertext(), "secret");
    assert_eq!(summary.host.nodes(), &BTreeSet::from([node]));

    let stored = fixture
        .hosts
        .list()
        .await
        .expect("lists")
        .into_iter()
        .find(|host| host.id() == summary.host.id())
        .expect("stored");
    assert_ne!(stored.password_ciphertext(), "secret");
}

#[tokio::test]
async fn a_host_reports_full_at_its_limit_and_refuses_new_databases() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 1), None)
        .await
        .expect("created");

    fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    let listed = fixture.service.list_hosts(None).await.expect("lists");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].database_count, 1);
    assert!(listed[0].full);

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.host.id()),
                name: Some("second".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("host is full");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_restricted_admin_sees_and_chooses_only_accessible_nodes() {
    let fixture = fixture();
    let first = NodeId::new();
    let second = NodeId::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, new_host(first, 10), None)
        .await
        .expect("created")
        .host;
    let mut global_new = new_host(first, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global_host = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;
    let mut foreign_new = new_host(second, 10);
    foreign_new.name = "foreign".to_owned();
    let foreign = fixture
        .service
        .create_host(UserId::new(), None, foreign_new, None)
        .await
        .expect("created")
        .host;

    let allowed = BTreeSet::from([first]);
    let visible = fixture
        .service
        .list_hosts(Some(&allowed))
        .await
        .expect("lists");
    let ids: Vec<_> = visible.iter().map(|summary| summary.host.id()).collect();
    assert!(ids.contains(&global.id()));
    assert!(ids.contains(&global_host.id()));
    assert!(!ids.contains(&foreign.id()));

    let error = fixture
        .service
        .host(foreign.id(), Some(&allowed))
        .await
        .expect_err("invisible");
    assert!(matches!(error, DomainError::NotFound { .. }), "{error}");

    let error = fixture
        .service
        .create_host(UserId::new(), None, new_host(second, 10), Some(&allowed))
        .await
        .expect_err("node outside scope");
    assert_eq!(error, DomainError::Forbidden);

    let error = fixture
        .service
        .update_host(
            UserId::new(),
            None,
            global.id(),
            UpdateDatabaseHost {
                nodes: Some(vec![second]),
                ..UpdateDatabaseHost::default()
            },
            Some(&allowed),
        )
        .await
        .expect_err("node outside scope");
    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn updating_a_host_reencrypts_a_new_password_and_keeps_the_old_one() {
    let fixture = fixture();
    let node = NodeId::new();
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let before = host.password_ciphertext().to_owned();

    let updated = fixture
        .service
        .update_host(
            UserId::new(),
            None,
            host.id(),
            UpdateDatabaseHost {
                password: Some("rotated".to_owned()),
                max_databases: Some(5),
                ..UpdateDatabaseHost::default()
            },
            None,
        )
        .await
        .expect("updated");
    assert_ne!(updated.host.password_ciphertext(), before);
    assert_ne!(updated.host.password_ciphertext(), "rotated");
    assert_eq!(updated.host.max_databases(), 5);

    let unchanged = fixture
        .service
        .update_host(
            UserId::new(),
            None,
            host.id(),
            UpdateDatabaseHost {
                name: Some("renamed".to_owned()),
                ..UpdateDatabaseHost::default()
            },
            None,
        )
        .await
        .expect("updated");
    assert_eq!(unchanged.host.name(), "renamed");
    assert_eq!(
        unchanged.host.password_ciphertext(),
        updated.host.password_ciphertext()
    );
}

#[tokio::test]
async fn a_host_holding_databases_cannot_be_deleted() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    let error = fixture
        .service
        .delete_host(UserId::new(), None, host.id(), None)
        .await
        .expect_err("still holds databases");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let empty = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    fixture
        .service
        .delete_host(UserId::new(), None, empty.id(), None)
        .await
        .expect("deleted");
    assert!(
        fixture
            .hosts
            .find_by_id(empty.id())
            .await
            .expect("lookup")
            .is_none()
    );
}

#[tokio::test]
async fn creating_a_database_provisions_the_prefixed_objects_and_returns_the_password() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "127.0.0.1".to_owned(),
                max_connections: Some(50),
            },
            false,
        )
        .await
        .expect("created");

    let expected_name = format!("{}_app", record.short_id());
    assert_eq!(created.database.name(), expected_name);
    assert_eq!(created.database.username(), expected_name);
    assert!(fixture.port.database_exists(host.id(), &expected_name));
    assert!(fixture.port.user_exists(host.id(), &expected_name));
    let password = created.password.expect("password is returned");
    assert_eq!(
        fixture.port.user_password(host.id(), &expected_name),
        Some(password.clone())
    );
    assert_eq!(
        fixture.port.user_max_connections(host.id(), &expected_name),
        Some(Some(50))
    );
    assert_ne!(created.database.password_ciphertext(), password);
    assert_eq!(
        fixture.activity.events(),
        vec!["admin.database_host_created", "server:database.create"]
    );
}

#[tokio::test]
async fn the_connection_limit_is_applied_to_the_created_user() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: Some(50),
            },
            false,
        )
        .await
        .expect("created");

    assert_eq!(created.database.max_connections(), Some(50));
    assert_eq!(
        fixture
            .port
            .user_max_connections(host.id(), created.database.username()),
        Some(Some(50))
    );
    assert!(
        fixture
            .port
            .calls()
            .iter()
            .any(|call| call == &format!("set_connection_limit:{}", created.database.username()))
    );
}

#[tokio::test]
async fn a_database_without_a_connection_limit_leaves_the_user_unlimited() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    assert_eq!(created.database.max_connections(), None);
    assert_eq!(
        fixture
            .port
            .user_max_connections(host.id(), created.database.username()),
        Some(None)
    );
    assert!(
        !fixture
            .port
            .calls()
            .iter()
            .any(|call| call.starts_with("set_connection_limit:"))
    );
}

#[tokio::test]
async fn an_invalid_database_name_is_rejected_before_reaching_the_host() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app;drop".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("invalid name");
    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert_eq!(fixture.port.calls(), Vec::<String>::new());
    assert_eq!(
        fixture
            .databases
            .list_by_server(record.id())
            .await
            .expect("lists"),
        Vec::<domain_databases::ServerDatabase>::new()
    );
}

#[tokio::test]
async fn a_name_needing_quoting_is_accepted_and_reaches_the_host_with_its_prefix() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app-db".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");
    assert_eq!(
        created.database.name(),
        format!("{}_app-db", record.short_id())
    );
    assert!(
        fixture
            .port
            .database_exists(host.id(), created.database.name())
    );
}

#[tokio::test]
async fn the_server_limit_is_refused_with_conflict() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 1);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("first".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("second".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("server limit reached");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_server_node_without_a_linked_host_is_refused_with_conflict() {
    let fixture = fixture();
    let node = NodeId::new();
    let other = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    fixture
        .service
        .create_host(UserId::new(), None, new_host(other, 10), None)
        .await
        .expect("created");

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("no linked host");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
}

#[tokio::test]
async fn a_global_host_is_refused_when_random_selection_is_disabled() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let mut global_new = new_host(node, 10);
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(global.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("global host needs random selection");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(fixture.port.calls(), Vec::<String>::new());
}

#[tokio::test]
async fn a_global_host_is_not_chosen_when_random_selection_is_disabled() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let mut global_new = new_host(node, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("global host needs random selection");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");
    assert_eq!(fixture.port.calls(), Vec::<String>::new());
    assert_eq!(fixture.port.database_count(global.id()), 0);
}

#[tokio::test]
async fn a_linked_host_is_chosen_over_a_global_host_when_random_selection_is_disabled() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let mut global_new = new_host(node, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;
    let linked = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    assert_eq!(created.database.host_id(), linked.id());
    assert!(
        !fixture
            .port
            .database_exists(global.id(), created.database.name())
    );
    assert!(
        fixture
            .port
            .database_exists(linked.id(), created.database.name())
    );
}

#[tokio::test]
async fn listing_hides_passwords_unless_revealed() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");
    let password = created.password.clone().expect("returned");

    let hidden = fixture
        .service
        .list_databases(record.id(), false)
        .await
        .expect("lists");
    assert_eq!(hidden.len(), 1);
    assert_eq!(hidden[0].password, None);

    let revealed = fixture
        .service
        .list_databases(record.id(), true)
        .await
        .expect("lists");
    assert_eq!(revealed[0].password, Some(password));
}

#[tokio::test]
async fn rotating_a_password_changes_the_remote_and_stored_credentials() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");
    let old_password = created.password.expect("returned");

    let rotated = fixture
        .service
        .rotate_password(owner, None, record.id(), created.database.id())
        .await
        .expect("rotated");
    let new_password = rotated.password.expect("returned");
    assert_ne!(new_password, old_password);
    assert_eq!(
        fixture
            .port
            .user_password(host.id(), created.database.username()),
        Some(new_password.clone())
    );
    assert_ne!(rotated.database.password_ciphertext(), new_password);

    let revealed = fixture
        .service
        .list_databases(record.id(), true)
        .await
        .expect("lists");
    assert_eq!(revealed[0].password, Some(new_password));
    assert_eq!(
        fixture.activity.events(),
        vec![
            "admin.database_host_created",
            "server:database.create",
            "server:database.rotate",
        ]
    );
}

#[tokio::test]
async fn a_failed_rotation_leaves_the_existing_account_usable() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");
    let old_password = created.password.clone().expect("returned");
    let before = created.database.password_ciphertext().to_owned();
    fixture.port.fail_rotations(Some("host refused".to_owned()));

    let error = fixture
        .service
        .rotate_password(owner, None, record.id(), created.database.id())
        .await
        .expect_err("rotation failed");
    assert!(matches!(error, DomainError::Unavailable(_)), "{error}");
    assert_eq!(
        fixture
            .port
            .user_password(host.id(), created.database.username()),
        Some(old_password.clone())
    );

    let stored = fixture
        .databases
        .find_by_id(created.database.id())
        .await
        .expect("lookup")
        .expect("stored");
    assert_eq!(stored.password_ciphertext(), before);
    let revealed = fixture
        .service
        .list_databases(record.id(), true)
        .await
        .expect("lists");
    assert_eq!(revealed[0].password, Some(old_password));
    assert_eq!(
        fixture.activity.events(),
        vec!["admin.database_host_created", "server:database.create"]
    );
}

#[tokio::test]
async fn deleting_a_database_removes_the_remote_objects_and_record() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    fixture
        .service
        .delete_database(owner, None, record.id(), created.database.id())
        .await
        .expect("deleted");

    assert!(
        !fixture
            .port
            .database_exists(host.id(), created.database.name())
    );
    assert!(
        !fixture
            .port
            .user_exists(host.id(), created.database.username())
    );
    assert!(
        fixture
            .databases
            .find_by_id(created.database.id())
            .await
            .expect("lookup")
            .is_none()
    );
    assert_eq!(
        fixture.activity.events(),
        vec![
            "admin.database_host_created",
            "server:database.create",
            "server:database.delete",
        ]
    );
}

#[tokio::test]
async fn a_database_of_another_server_cannot_be_rotated_or_deleted() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    let other_server = ServerId::new();
    let rotate = fixture
        .service
        .rotate_password(owner, None, other_server, created.database.id())
        .await
        .expect_err("foreign database");
    assert!(matches!(rotate, DomainError::NotFound { .. }), "{rotate}");
    let delete = fixture
        .service
        .delete_database(owner, None, other_server, created.database.id())
        .await
        .expect_err("foreign database");
    assert!(matches!(delete, DomainError::NotFound { .. }), "{delete}");
}

#[tokio::test]
async fn random_selection_uses_a_global_host_and_generates_unique_names() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let mut global_new = new_host(node, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;

    let first = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: None,
                remote: "%".to_owned(),
                max_connections: None,
            },
            true,
        )
        .await
        .expect("created");

    assert_eq!(first.database.host_id(), global.id());
    let prefix = format!("{}_", record.short_id());
    let generated = first
        .database
        .name()
        .strip_prefix(&prefix)
        .expect("the generated name carries the server prefix");
    assert_ne!(generated, "");
    assert!(
        generated
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    );
    assert_eq!(first.database.username(), first.database.name());
    assert!(
        fixture
            .port
            .database_exists(global.id(), first.database.name())
    );
    assert!(
        fixture
            .port
            .user_exists(global.id(), first.database.username())
    );
    assert!(first.password.is_some());

    let second = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: None,
                remote: "%".to_owned(),
                max_connections: None,
            },
            true,
        )
        .await
        .expect("created");
    assert_ne!(second.database.name(), first.database.name());
    assert_eq!(
        fixture.activity.events(),
        vec![
            "admin.database_host_created",
            "server:database.create",
            "server:database.create",
        ]
    );
}

#[tokio::test]
async fn random_selection_skips_a_full_linked_host_for_an_available_global_host() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let full = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 1), None)
        .await
        .expect("created")
        .host;
    fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(full.id()),
                name: Some("taken".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");
    let mut global_new = new_host(node, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: None,
                remote: "%".to_owned(),
                max_connections: None,
            },
            true,
        )
        .await
        .expect("created");

    assert_eq!(created.database.host_id(), global.id());
    assert_ne!(
        created.database.name(),
        format!("{}_taken", record.short_id())
    );
    assert!(
        fixture
            .port
            .database_exists(global.id(), created.database.name())
    );
}

#[tokio::test]
async fn omitting_the_name_without_random_selection_is_rejected() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let error = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: None,
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect_err("name is required");

    assert!(matches!(error, DomainError::Validation { .. }), "{error}");
    assert_eq!(fixture.port.calls(), Vec::<String>::new());
    assert_eq!(
        fixture
            .databases
            .list_by_server(record.id())
            .await
            .expect("lists"),
        Vec::<domain_databases::ServerDatabase>::new()
    );
}

#[tokio::test]
async fn an_explicit_global_host_is_accepted_when_random_selection_is_enabled() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let mut global_new = new_host(node, 10);
    global_new.name = "global".to_owned();
    global_new.nodes = Vec::new();
    let global = fixture
        .service
        .create_host(UserId::new(), None, global_new, None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(global.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            true,
        )
        .await
        .expect("created");

    assert_eq!(created.database.host_id(), global.id());
    assert_eq!(
        created.database.name(),
        format!("{}_app", record.short_id())
    );
}

#[tokio::test]
async fn random_selection_uses_a_linked_host_when_it_is_the_only_candidate() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(UserId::new(), None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    let created = fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: None,
                name: None,
                remote: "%".to_owned(),
                max_connections: None,
            },
            true,
        )
        .await
        .expect("created");

    assert_eq!(created.database.host_id(), host.id());
    assert!(
        created
            .database
            .name()
            .starts_with(&format!("{}_", record.short_id()))
    );
}

#[tokio::test]
async fn database_activity_carries_actor_and_subjects() {
    let fixture = fixture();
    let node = NodeId::new();
    let owner = UserId::new();
    let admin = UserId::new();
    let record = server(owner, node, 5);
    fixture.servers.create(&record).await.expect("stored");
    let host = fixture
        .service
        .create_host(admin, None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;
    fixture
        .service
        .create_database(
            owner,
            None,
            record.id(),
            NewServerDatabase {
                host_id: Some(host.id()),
                name: Some("app".to_owned()),
                remote: "%".to_owned(),
                max_connections: None,
            },
            false,
        )
        .await
        .expect("created");

    let drafts = fixture.activity.drafts.lock().expect("lock");
    assert_eq!(drafts[0].event, "admin.database_host_created");
    assert_eq!(drafts[0].actor, Some(admin));
    assert_eq!(drafts[0].subjects, vec![AuditSubject::user(admin, None)]);
    assert_eq!(drafts[1].event, "server:database.create");
    assert_eq!(drafts[1].actor, Some(owner));
    assert_eq!(
        drafts[1].subjects,
        vec![AuditSubject::server(record.id(), None)]
    );
}

#[tokio::test]
async fn updating_a_host_audits_changed_fields_and_redacts_the_password() {
    let fixture = fixture();
    let node = NodeId::new();
    let admin = UserId::new();
    let host = fixture
        .service
        .create_host(admin, None, new_host(node, 10), None)
        .await
        .expect("created")
        .host;

    fixture
        .service
        .update_host(
            admin,
            None,
            host.id(),
            UpdateDatabaseHost {
                password: Some("rotated".to_owned()),
                max_databases: Some(5),
                ..UpdateDatabaseHost::default()
            },
            None,
        )
        .await
        .expect("updated");
    fixture
        .service
        .update_host(
            admin,
            None,
            host.id(),
            UpdateDatabaseHost {
                max_databases: Some(5),
                ..UpdateDatabaseHost::default()
            },
            None,
        )
        .await
        .expect("unchanged");

    let drafts = fixture.activity.drafts.lock().expect("lock");
    let audits: Vec<_> = drafts
        .iter()
        .filter(|draft| draft.event == "admin.database_host_updated")
        .collect();
    assert_eq!(audits.len(), 1);
    let changes = &audits[0].changes;
    let find = |field: &str| {
        changes
            .iter()
            .find(|change| change.field() == field)
            .expect("change")
    };
    assert_eq!(
        find("max_databases").previous(),
        Some(&serde_json::json!(10))
    );
    assert_eq!(find("max_databases").current(), Some(&serde_json::json!(5)));
    let password = find("password");
    assert!(password.is_redacted());
    assert_eq!(password.previous(), None);
    assert_eq!(password.current(), None);
    assert!(changes.iter().all(|change| change.field() != "name"));
}
