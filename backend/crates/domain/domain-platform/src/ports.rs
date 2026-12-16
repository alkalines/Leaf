//! Platform repository ports, their in-memory fakes, and contract suites.
//!
//! Each platform entity gets a focused CRUD port. The shared shape (create,
//! find by id, update, delete, list) lives in one macro so every adapter is
//! tested by the same contract.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use leaf_kernel::error::DomainError;

/// Generates a CRUD repository trait, an in-memory fake, and a contract suite.
macro_rules! crud_repository {
    (
        $(#[$meta:meta])*
        $trait_name:ident,
        $fake_name:ident,
        $id:ty,
        $entity:ty,
        $sample:expr,
        $mutate:expr,
        $contract:ident
    ) => {
        $(#[$meta])*
        #[async_trait]
        pub trait $trait_name: Send + Sync {
            /// Store a new record.
            async fn create(&self, record: &$entity) -> Result<(), DomainError>;

            /// Find a record by identifier.
            async fn find_by_id(&self, id: $id) -> Result<Option<$entity>, DomainError>;

            /// Replace the stored record of an existing record.
            async fn update(&self, record: &$entity) -> Result<(), DomainError>;

            /// Remove a record.
            async fn delete(&self, id: $id) -> Result<(), DomainError>;

            /// Every record.
            async fn list(&self) -> Result<Vec<$entity>, DomainError>;
        }

        /// In-memory implementation of the generated repository port.
        #[derive(Debug, Default)]
        pub struct $fake_name {
            records: Mutex<Vec<$entity>>,
        }

        impl $fake_name {
            fn lock(&self) -> MutexGuard<'_, Vec<$entity>> {
                self.records.lock().unwrap_or_else(PoisonError::into_inner)
            }
        }

        #[async_trait]
        impl $trait_name for $fake_name {
            async fn create(&self, record: &$entity) -> Result<(), DomainError> {
                let mut records = self.lock();
                if records.iter().any(|stored| stored.id().as_uuid() == record.id().as_uuid()) {
                    return Err(DomainError::conflict("record already exists"));
                }
                records.push(record.clone());
                Ok(())
            }

            async fn find_by_id(&self, id: $id) -> Result<Option<$entity>, DomainError> {
                Ok(self
                    .lock()
                    .iter()
                    .find(|record| record.id().as_uuid() == id.as_uuid())
                    .cloned())
            }
            async fn update(&self, record: &$entity) -> Result<(), DomainError> {
                let mut records = self.lock();
                let stored = records
                    .iter_mut()
                    .find(|stored| stored.id().as_uuid() == record.id().as_uuid())
                    .ok_or_else(|| DomainError::not_found("record"))?;
                *stored = record.clone();
                Ok(())
            }

            async fn delete(&self, id: $id) -> Result<(), DomainError> {
                self.lock().retain(|record| record.id().as_uuid() != id.as_uuid());
                Ok(())
            }

            async fn list(&self) -> Result<Vec<$entity>, DomainError> {
                Ok(self.lock().clone())
            }
        }

        /// Run the repository contract against one implementation.
        ///
        /// # Panics
        ///
        /// Panics when the implementation under test breaks the contract.
        pub async fn $contract(build: impl Fn() -> Arc<dyn $trait_name>) {
            let repository = build();
            let record: $entity = ($sample)();
            let id = record.id();
            repository.create(&record).await.expect("create succeeds");
            assert_eq!(
                repository.find_by_id(id).await.expect("lookup"),
                Some(record.clone())
            );

            let duplicate = repository
                .create(&record)
                .await
                .expect_err("duplicate create is refused");
            assert!(matches!(duplicate, DomainError::Conflict(_)));

            let mut updated = record.clone();
            let mutate: fn(&mut $entity) = $mutate;
            mutate(&mut updated);
            repository.update(&updated).await.expect("update succeeds");
            assert_eq!(
                repository.find_by_id(id).await.expect("lookup"),
                Some(updated.clone())
            );
            assert_eq!(repository.list().await.expect("list"), vec![updated]);

            repository.delete(id).await.expect("delete succeeds");
            assert_eq!(repository.find_by_id(id).await.expect("lookup"), None);
        }
    };
}

use crate::access::{AdminAcl, ApiCredential};
use crate::ids::{
    AclId, ApiCredentialId, BaremetalId, DatacenterId, DnsPlanId, EmailTemplateId, ImportSourceId,
    LoadBalancerId, NodeGroupId, NoticeId, PassthroughDeviceId, RecipeId, ServerGroupId,
    UserPlanId, VpsPlanId,
};
use crate::infrastructure::{
    BaremetalServer, Datacenter, ImportSource, LoadBalancer, NodeGroup, PassthroughDevice,
    ServerGroup,
};
use crate::panel::{Branding, EmailSettings, EmailTemplate, Notice, PanelSetting, Recipe};
use crate::plans::{DnsPlan, UserPlan, VpsPlan};

crud_repository!(
    /// Storage for VPS plans.
    VpsPlanRepository,
    InMemoryVpsPlanRepository,
    VpsPlanId,
    VpsPlan,
    || {
        VpsPlan::new(
            VpsPlanId::new(),
            "starter".to_owned(),
            crate::plans::PlanResources::new(2, 4096, 40, 1000).expect("valid"),
            crate::plans::PlanFeatures::default(),
            0,
        )
        .expect("valid plan")
    },
    |plan| plan.set_enabled(false),
    run_vps_plan_contract
);

crud_repository!(
    /// Storage for user plans.
    UserPlanRepository,
    InMemoryUserPlanRepository,
    UserPlanId,
    UserPlan,
    || {
        UserPlan::new(
            UserPlanId::new(),
            "basic".to_owned(),
            crate::plans::UserPlanCaps::default(),
        )
        .expect("valid plan")
    },
    |plan| plan.set_caps(crate::plans::UserPlanCaps {
        max_servers: 3,
        ..crate::plans::UserPlanCaps::default()
    }),
    run_user_plan_contract
);

crud_repository!(
    /// Storage for DNS plans.
    DnsPlanRepository,
    InMemoryDnsPlanRepository,
    DnsPlanId,
    DnsPlan,
    || DnsPlan::new(DnsPlanId::new(), "small".to_owned(), 2, 50).expect("valid plan"),
    |_plan| {},
    run_dns_plan_contract
);

crud_repository!(
    /// Storage for administrator ACLs.
    AclRepository,
    InMemoryAclRepository,
    AclId,
    AdminAcl,
    || {
        AdminAcl::new(
            AclId::new(),
            "media".to_owned(),
            [crate::access::AclResource::Media],
        )
        .expect("valid acl")
    },
    |acl| {
        acl.set_resources([crate::access::AclResource::Servers]);
    },
    run_acl_contract
);

crud_repository!(
    /// Storage for API credential pairs.
    ApiCredentialRepository,
    InMemoryApiCredentialRepository,
    ApiCredentialId,
    ApiCredential,
    || {
        ApiCredential::new(
            ApiCredentialId::new(),
            "key-1".to_owned(),
            leaf_kernel::id::UserId::new(),
            crate::access::CredentialScope::EndUser,
            "$argon2id$hash".to_owned(),
        )
        .expect("valid credential")
    },
    |credential| credential.revoke(),
    run_api_credential_contract
);

crud_repository!(
    /// Storage for node groups.
    NodeGroupRepository,
    InMemoryNodeGroupRepository,
    NodeGroupId,
    NodeGroup,
    || NodeGroup::new(NodeGroupId::new(), "eu-west".to_owned()).expect("valid group"),
    |group| group.add_node(leaf_kernel::id::NodeId::new()),
    run_node_group_contract
);

crud_repository!(
    /// Storage for server groups.
    ServerGroupRepository,
    InMemoryServerGroupRepository,
    ServerGroupId,
    ServerGroup,
    || ServerGroup::new(ServerGroupId::new(), "web".to_owned()).expect("valid group"),
    |group| group.add_member(leaf_kernel::id::ServerId::new()),
    run_server_group_contract
);

crud_repository!(
    /// Storage for import sources.
    ImportSourceRepository,
    InMemoryImportSourceRepository,
    ImportSourceId,
    ImportSource,
    || {
        ImportSource::new(
            ImportSourceId::new(),
            crate::infrastructure::ImportPlatform::Proxmox,
            "https://pve.example.test:8006".to_owned(),
        )
        .expect("valid source")
    },
    |source| source.set_credentials(Some("enc:v1:token".to_owned())),
    run_import_source_contract
);

crud_repository!(
    /// Storage for the datacenter hierarchy.
    DatacenterRepository,
    InMemoryDatacenterRepository,
    DatacenterId,
    Datacenter,
    || Datacenter::new(DatacenterId::new(), "eu-west-1".to_owned()).expect("valid datacenter"),
    |datacenter| datacenter.add_floor(crate::infrastructure::Floor {
        id: crate::ids::FloorId::new(),
        name: "floor-1".to_owned(),
        racks: Vec::new(),
    }),
    run_datacenter_contract
);

crud_repository!(
    /// Storage for baremetal servers.
    BaremetalRepository,
    InMemoryBaremetalRepository,
    BaremetalId,
    BaremetalServer,
    || {
        BaremetalServer::new(
            BaremetalId::new(),
            "bm-1".to_owned(),
            "2x Xeon".to_owned(),
            crate::infrastructure::ManagementController::Ipmi,
            "10.0.0.20".to_owned(),
        )
        .expect("valid baremetal server")
    },
    |server| server.power_on(),
    run_baremetal_contract
);

crud_repository!(
    /// Storage for load balancers.
    LoadBalancerRepository,
    InMemoryLoadBalancerRepository,
    LoadBalancerId,
    LoadBalancer,
    || {
        LoadBalancer::new(
            LoadBalancerId::new(),
            "web-lb".to_owned(),
            "0.0.0.0".to_owned(),
            443,
            crate::infrastructure::LoadBalancerMode::Http,
            crate::infrastructure::LoadBalancerAlgorithm::RoundRobin,
        )
        .expect("valid load balancer")
    },
    |balancer| balancer.set_health_check_path("/health".to_owned()),
    run_load_balancer_contract
);

crud_repository!(
    /// Storage for passthrough devices.
    PassthroughDeviceRepository,
    InMemoryPassthroughDeviceRepository,
    PassthroughDeviceId,
    PassthroughDevice,
    || {
        PassthroughDevice::new(
            PassthroughDeviceId::new(),
            leaf_kernel::id::NodeId::new(),
            "10de".to_owned(),
            "2204".to_owned(),
            crate::infrastructure::DeviceKind::Gpu,
        )
        .expect("valid device")
    },
    |device| device.mark_vga_controller(),
    run_passthrough_device_contract
);

crud_repository!(
    /// Storage for panel notices.
    NoticeRepository,
    InMemoryNoticeRepository,
    NoticeId,
    Notice,
    || {
        Notice::new(
            NoticeId::new(),
            "Maintenance".to_owned(),
            "Saturday 02:00 UTC".to_owned(),
            crate::panel::NoticeAudience::All,
        )
        .expect("valid notice")
    },
    |notice| notice.set_active(false),
    run_notice_contract
);

crud_repository!(
    /// Storage for email templates.
    EmailTemplateRepository,
    InMemoryEmailTemplateRepository,
    EmailTemplateId,
    EmailTemplate,
    || {
        EmailTemplate::new(
            crate::ids::EmailTemplateId::new(),
            crate::panel::EmailTemplateKind::ServerCreated,
            "Server created".to_owned(),
            "Server {{name}} is ready".to_owned(),
        )
        .expect("valid template")
    },
    |template| {
        let _ = template.edit(
            "Server created".to_owned(),
            "Server {{name}} ({{ip}}) is ready".to_owned(),
        );
    },
    run_email_template_contract
);

crud_repository!(
    /// Storage for recipes.
    RecipeRepository,
    InMemoryRecipeRepository,
    RecipeId,
    Recipe,
    || {
        Recipe::new(
            RecipeId::new(),
            "hardening".to_owned(),
            "Disable root login".to_owned(),
            vec!["ubuntu".to_owned()],
            "#!/bin/bash\nset -e\n".to_owned(),
        )
        .expect("valid recipe")
    },
    |recipe| {
        let _ = recipe.edit(
            "hardening".to_owned(),
            "Disable root login".to_owned(),
            vec!["ubuntu".to_owned(), "debian".to_owned()],
            "#!/bin/bash\nset -e\n".to_owned(),
        );
    },
    run_recipe_contract
);

/// Storage for the panel settings document: branding and mail settings.
#[async_trait]
pub trait PanelSettingsRepository: Send + Sync {
    /// Store a setting.
    async fn save(&self, setting: &PanelSetting) -> Result<(), DomainError>;

    /// Find a setting by key.
    async fn find(&self, key: &str) -> Result<Option<PanelSetting>, DomainError>;

    /// Remove a setting.
    async fn delete(&self, key: &str) -> Result<(), DomainError>;

    /// Every setting.
    async fn list(&self) -> Result<Vec<PanelSetting>, DomainError>;

    /// Load the branding document, or the defaults when none is stored.
    async fn load_branding(&self) -> Result<Branding, DomainError>;

    /// Store the branding document.
    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError>;

    /// Load the mail settings, when configured.
    async fn load_email_settings(&self) -> Result<Option<EmailSettings>, DomainError>;

    /// Store the mail settings.
    async fn save_email_settings(&self, settings: &EmailSettings) -> Result<(), DomainError>;
}

/// In-memory panel settings storage.
#[derive(Debug, Default)]
pub struct InMemoryPanelSettingsRepository {
    settings: Mutex<Vec<PanelSetting>>,
    branding: Mutex<Option<Branding>>,
    email: Mutex<Option<EmailSettings>>,
}

#[async_trait]
impl PanelSettingsRepository for InMemoryPanelSettingsRepository {
    async fn save(&self, setting: &PanelSetting) -> Result<(), DomainError> {
        let mut settings = self.settings.lock().unwrap_or_else(PoisonError::into_inner);
        settings.retain(|stored| stored.key() != setting.key());
        settings.push(setting.clone());
        Ok(())
    }

    async fn find(&self, key: &str) -> Result<Option<PanelSetting>, DomainError> {
        Ok(self
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|stored| stored.key() == key)
            .cloned())
    }

    async fn delete(&self, key: &str) -> Result<(), DomainError> {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|stored| stored.key() != key);
        Ok(())
    }

    async fn list(&self) -> Result<Vec<PanelSetting>, DomainError> {
        Ok(self
            .settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    async fn load_branding(&self) -> Result<Branding, DomainError> {
        Ok(self
            .branding
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_default())
    }

    async fn save_branding(&self, branding: &Branding) -> Result<(), DomainError> {
        *self.branding.lock().unwrap_or_else(PoisonError::into_inner) = Some(branding.clone());
        Ok(())
    }

    async fn load_email_settings(&self) -> Result<Option<EmailSettings>, DomainError> {
        Ok(self
            .email
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    async fn save_email_settings(&self, settings: &EmailSettings) -> Result<(), DomainError> {
        *self.email.lock().unwrap_or_else(PoisonError::into_inner) = Some(settings.clone());
        Ok(())
    }
}

/// Run the [`PanelSettingsRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_panel_settings_contract(build: impl Fn() -> Arc<dyn PanelSettingsRepository>) {
    let repository = build();
    let setting =
        PanelSetting::new("site.name".to_owned(), "Leaf".to_owned(), false).expect("valid setting");
    repository.save(&setting).await.expect("save succeeds");
    assert_eq!(
        repository.find("site.name").await.expect("lookup"),
        Some(setting.clone())
    );

    let mut updated = setting.clone();
    updated.set_value("Acme".to_owned()).expect("writable");
    repository.save(&updated).await.expect("save succeeds");
    assert_eq!(
        repository.find("site.name").await.expect("lookup"),
        Some(updated.clone())
    );
    assert_eq!(repository.list().await.expect("list"), vec![updated]);
    repository
        .delete("site.name")
        .await
        .expect("delete succeeds");
    assert_eq!(repository.find("site.name").await.expect("lookup"), None);

    let default_branding = repository.load_branding().await.expect("default");
    assert_eq!(default_branding.site_name(), "Leaf");

    let mut branding = default_branding;
    branding
        .set_site_name("Acme Cloud".to_owned())
        .expect("valid name");
    repository.save_branding(&branding).await.expect("save");
    assert_eq!(repository.load_branding().await.expect("load"), branding);

    assert!(
        repository
            .load_email_settings()
            .await
            .expect("load")
            .is_none()
    );
    let email = EmailSettings::new(
        crate::panel::MailTransport::Smtp,
        "smtp.example.test".to_owned(),
        587,
        "mailer".to_owned(),
        "panel@example.test".to_owned(),
    )
    .expect("valid settings");
    repository.save_email_settings(&email).await.expect("save");
    assert_eq!(
        repository.load_email_settings().await.expect("load"),
        Some(email)
    );
}

/// Storage for extension hook registrations.
#[async_trait]
pub trait HookRepository: Send + Sync {
    /// Store a registration.
    async fn register(
        &self,
        registration: &crate::panel::HookRegistration,
    ) -> Result<(), DomainError>;

    /// Remove a registration for an extension at a point.
    async fn unregister(
        &self,
        point: crate::panel::HookPoint,
        extension: &str,
    ) -> Result<(), DomainError>;

    /// Every registration.
    async fn list(&self) -> Result<Vec<crate::panel::HookRegistration>, DomainError>;
}

/// In-memory hook registration storage.
#[derive(Debug, Default)]
pub struct InMemoryHookRepository {
    registrations: Mutex<Vec<crate::panel::HookRegistration>>,
}

#[async_trait]
impl HookRepository for InMemoryHookRepository {
    async fn register(
        &self,
        registration: &crate::panel::HookRegistration,
    ) -> Result<(), DomainError> {
        let mut registrations = self
            .registrations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        registrations.retain(|stored| {
            !(stored.point() == registration.point()
                && stored.extension() == registration.extension())
        });
        registrations.push(registration.clone());
        Ok(())
    }

    async fn unregister(
        &self,
        point: crate::panel::HookPoint,
        extension: &str,
    ) -> Result<(), DomainError> {
        self.registrations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|stored| !(stored.point() == point && stored.extension() == extension));
        Ok(())
    }

    async fn list(&self) -> Result<Vec<crate::panel::HookRegistration>, DomainError> {
        Ok(self
            .registrations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// Run the [`HookRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_hook_contract(build: impl Fn() -> Arc<dyn HookRepository>) {
    let repository = build();
    let registration = crate::panel::HookRegistration::new(
        crate::panel::HookPoint::ServerCreate,
        "audit".to_owned(),
        10,
    )
    .expect("valid registration");
    repository.register(&registration).await.expect("register");
    assert_eq!(
        repository.list().await.expect("list"),
        vec![registration.clone()]
    );

    let updated = crate::panel::HookRegistration::new(
        crate::panel::HookPoint::ServerCreate,
        "audit".to_owned(),
        5,
    )
    .expect("valid registration");
    repository.register(&updated).await.expect("replace");
    assert_eq!(repository.list().await.expect("list"), vec![updated]);

    repository
        .unregister(crate::panel::HookPoint::ServerCreate, "audit")
        .await
        .expect("unregister");
    assert_eq!(repository.list().await.expect("list"), Vec::new());
}

/// Storage for high-availability records.
#[async_trait]
pub trait HighAvailabilityRepository: Send + Sync {
    /// Store or replace a server's HA record.
    async fn save(
        &self,
        record: &crate::infrastructure::HighAvailability,
    ) -> Result<(), DomainError>;

    /// Find a server's HA record.
    async fn find_by_server(
        &self,
        server_id: leaf_kernel::id::ServerId,
    ) -> Result<Option<crate::infrastructure::HighAvailability>, DomainError>;

    /// Every HA record.
    async fn list(&self) -> Result<Vec<crate::infrastructure::HighAvailability>, DomainError>;
}

/// In-memory high-availability storage.
#[derive(Debug, Default)]
pub struct InMemoryHighAvailabilityRepository {
    records: Mutex<Vec<crate::infrastructure::HighAvailability>>,
}

#[async_trait]
impl HighAvailabilityRepository for InMemoryHighAvailabilityRepository {
    async fn save(
        &self,
        record: &crate::infrastructure::HighAvailability,
    ) -> Result<(), DomainError> {
        let mut records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
        records.retain(|stored| stored.server_id() != record.server_id());
        records.push(record.clone());
        Ok(())
    }

    async fn find_by_server(
        &self,
        server_id: leaf_kernel::id::ServerId,
    ) -> Result<Option<crate::infrastructure::HighAvailability>, DomainError> {
        Ok(self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|record| record.server_id() == server_id)
            .cloned())
    }

    async fn list(&self) -> Result<Vec<crate::infrastructure::HighAvailability>, DomainError> {
        Ok(self
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }
}

/// Run the [`HighAvailabilityRepository`] contract against one implementation.
///
/// # Panics
///
/// Panics when the implementation under test breaks the contract.
pub async fn run_high_availability_contract(
    build: impl Fn() -> Arc<dyn HighAvailabilityRepository>,
) {
    let repository = build();
    let server = leaf_kernel::id::ServerId::new();
    let mut record =
        crate::infrastructure::HighAvailability::new(server, leaf_kernel::id::NodeId::new());
    repository.save(&record).await.expect("save");
    assert_eq!(
        repository.find_by_server(server).await.expect("lookup"),
        Some(record.clone())
    );

    record.enable(true).expect("enable with shared storage");
    repository.save(&record).await.expect("update");
    assert_eq!(
        repository.find_by_server(server).await.expect("lookup"),
        Some(record.clone())
    );
    assert_eq!(repository.list().await.expect("list"), vec![record]);
}

/// Every generated contract test in one module, run against the fakes.
#[cfg(feature = "fakes")]
#[cfg(test)]
mod contract_tests {
    use std::sync::Arc;

    use super::*;

    #[tokio::test]
    async fn in_memory_vps_plan_repository_honours_the_contract() {
        run_vps_plan_contract(|| {
            Arc::new(InMemoryVpsPlanRepository::default()) as Arc<dyn VpsPlanRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_user_plan_repository_honours_the_contract() {
        run_user_plan_contract(|| {
            Arc::new(InMemoryUserPlanRepository::default()) as Arc<dyn UserPlanRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_dns_plan_repository_honours_the_contract() {
        run_dns_plan_contract(|| {
            Arc::new(InMemoryDnsPlanRepository::default()) as Arc<dyn DnsPlanRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_acl_repository_honours_the_contract() {
        run_acl_contract(|| Arc::new(InMemoryAclRepository::default()) as Arc<dyn AclRepository>)
            .await;
    }

    #[tokio::test]
    async fn in_memory_api_credential_repository_honours_the_contract() {
        run_api_credential_contract(|| {
            Arc::new(InMemoryApiCredentialRepository::default()) as Arc<dyn ApiCredentialRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_node_group_repository_honours_the_contract() {
        run_node_group_contract(|| {
            Arc::new(InMemoryNodeGroupRepository::default()) as Arc<dyn NodeGroupRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_server_group_repository_honours_the_contract() {
        run_server_group_contract(|| {
            Arc::new(InMemoryServerGroupRepository::default()) as Arc<dyn ServerGroupRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_import_source_repository_honours_the_contract() {
        run_import_source_contract(|| {
            Arc::new(InMemoryImportSourceRepository::default()) as Arc<dyn ImportSourceRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_datacenter_repository_honours_the_contract() {
        run_datacenter_contract(|| {
            Arc::new(InMemoryDatacenterRepository::default()) as Arc<dyn DatacenterRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_baremetal_repository_honours_the_contract() {
        run_baremetal_contract(|| {
            Arc::new(InMemoryBaremetalRepository::default()) as Arc<dyn BaremetalRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_load_balancer_repository_honours_the_contract() {
        run_load_balancer_contract(|| {
            Arc::new(InMemoryLoadBalancerRepository::default()) as Arc<dyn LoadBalancerRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_passthrough_device_repository_honours_the_contract() {
        run_passthrough_device_contract(|| {
            Arc::new(InMemoryPassthroughDeviceRepository::default())
                as Arc<dyn PassthroughDeviceRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_notice_repository_honours_the_contract() {
        run_notice_contract(|| {
            Arc::new(InMemoryNoticeRepository::default()) as Arc<dyn NoticeRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_email_template_repository_honours_the_contract() {
        run_email_template_contract(|| {
            Arc::new(InMemoryEmailTemplateRepository::default()) as Arc<dyn EmailTemplateRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_recipe_repository_honours_the_contract() {
        run_recipe_contract(|| {
            Arc::new(InMemoryRecipeRepository::default()) as Arc<dyn RecipeRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_panel_settings_repository_honours_the_contract() {
        run_panel_settings_contract(|| {
            Arc::new(InMemoryPanelSettingsRepository::default()) as Arc<dyn PanelSettingsRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_hook_repository_honours_the_contract() {
        run_hook_contract(|| {
            Arc::new(InMemoryHookRepository::default()) as Arc<dyn HookRepository>
        })
        .await;
    }

    #[tokio::test]
    async fn in_memory_high_availability_repository_honours_the_contract() {
        run_high_availability_contract(|| {
            Arc::new(InMemoryHighAvailabilityRepository::default())
                as Arc<dyn HighAvailabilityRepository>
        })
        .await;
    }
}
