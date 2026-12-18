//! Runtime panel settings: environment locks, demo mode, validation, and
//! derived behavior.

use std::sync::Arc;

use app_settings::{SettingsEnvironment, SettingsService};
use domain_settings::fakes::InMemorySettingsRepository;
use domain_settings::{
    DisplayUnits, MailNotification, PanelSettingsUpdate, RateLimitActionSetting,
};

fn service() -> SettingsService {
    SettingsService::new(Arc::new(InMemorySettingsRepository::default()))
}

#[tokio::test]
async fn settings_round_trip_and_apply_to_runtime() {
    let service = service();
    let view = service
        .set_panel_settings(PanelSettingsUpdate {
            display_units: Some(DisplayUnits::Decimal),
            file_edit_limit_bytes: Some(2 * 1024 * 1024),
            activity_hide_admin: Some(true),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("valid save");

    assert_eq!(view.general.display_units, "decimal");
    assert_eq!(view.general.file_edit_limit_bytes, 2 * 1024 * 1024);
    assert!(view.operations.activity_hide_admin);
    let current = service.current_panel_settings();
    assert_eq!(current.display_units(), DisplayUnits::Decimal);
    assert!(current.activity_hide_admin());
}

#[tokio::test]
async fn environment_override_wins_and_locks_changes() {
    let mut environment = SettingsEnvironment::default();
    environment.set_override("display_units", "decimal");
    let service = SettingsService::with_environment(
        Arc::new(InMemorySettingsRepository::default()),
        environment,
    );

    let view = service.panel_settings().await.expect("loads");
    assert_eq!(view.general.display_units, "decimal");
    assert!(
        view.locks
            .locked_fields
            .contains(&"display_units".to_owned())
    );

    let refused = service
        .set_panel_settings(PanelSettingsUpdate {
            display_units: Some(DisplayUnits::Binary),
            ..PanelSettingsUpdate::default()
        })
        .await;
    assert!(refused.is_err());
}

#[tokio::test]
async fn demo_mode_and_read_only_source_refuse_saves() {
    let demo = SettingsService::with_environment(
        Arc::new(InMemorySettingsRepository::default()),
        SettingsEnvironment::new(true, false, std::collections::BTreeMap::default()),
    );
    assert!(demo.demo_mode());
    assert!(
        demo.set_panel_settings(PanelSettingsUpdate::default())
            .await
            .is_err()
    );

    let read_only = SettingsService::with_environment(
        Arc::new(InMemorySettingsRepository::default()),
        SettingsEnvironment::new(false, true, std::collections::BTreeMap::default()),
    );
    assert!(read_only.read_only());
    assert!(
        read_only
            .set_panel_settings(PanelSettingsUpdate::default())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn mail_notification_toggles_gate_events() {
    let service = service();
    service
        .set_panel_settings(PanelSettingsUpdate {
            mail_notifications: Some(domain_settings::MailNotificationsUpdate {
                account_created: Some(false),
                ..domain_settings::MailNotificationsUpdate::default()
            }),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let toggles = service.mail_notifications();
    assert!(!toggles.allows(MailNotification::AccountCreated));
    assert!(toggles.allows(MailNotification::SubuserAdded));
}

#[tokio::test]
async fn binary_units_report_2048_mb_as_2_gib() {
    let service = service();
    let settings = service.current_panel_settings();
    assert_eq!(settings.display_units(), DisplayUnits::Binary);
    assert_eq!(settings.display_units().format_memory_mb(2048), "2 GiB");
}

#[tokio::test]
async fn rate_limit_update_changes_the_current_policy() {
    let service = service();
    let mut limits = std::collections::BTreeMap::new();
    limits.insert(
        RateLimitActionSetting::FilePull,
        domain_settings::RateLimitSetting::new(2, 30).expect("valid"),
    );
    service
        .set_panel_settings(PanelSettingsUpdate {
            rate_limits: Some(limits),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");

    let policy = service
        .current_panel_settings()
        .rate_limit(RateLimitActionSetting::FilePull);
    assert_eq!(policy.limit(), 2);
    assert_eq!(policy.period_seconds(), 30);
}

#[tokio::test]
async fn client_features_follow_the_runtime_settings() {
    let service = service();
    assert!(service.current_panel_settings().client_databases_enabled());
    assert!(
        !service
            .current_panel_settings()
            .client_allocations_enabled()
    );
    service
        .set_panel_settings(PanelSettingsUpdate {
            client_allocations_enabled: Some(true),
            client_databases_enabled: Some(false),
            client_databases_allow_random: Some(false),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("saved");
    let settings = service.current_panel_settings();
    assert!(settings.client_allocations_enabled());
    assert!(!settings.client_databases_enabled());
    assert!(!settings.client_databases_allow_random());
    let view = service.panel_settings().await.expect("loads");
    assert!(!view.general.client_databases_allow_random);
}

#[tokio::test]
async fn extension_providers_appear_in_the_settings_catalogs() {
    let registry = Arc::new(domain_extensions::ExtensionPointRegistry::new());
    registry
        .register(
            "providers",
            domain_extensions::ResolvedExtensionPoints {
                captcha_providers: vec![domain_extensions::CaptchaProviderDefinition {
                    name: "turnstile".into(),
                    label: "Cloudflare Turnstile".into(),
                }],
                avatar_providers: vec![domain_extensions::AvatarProviderDefinition {
                    name: "boring-avatars".into(),
                    label: "Boring Avatars".into(),
                }],
                ..domain_extensions::ResolvedExtensionPoints::default()
            },
        )
        .expect("register providers");
    let service = service().with_extension_points(registry);
    let view = service.panel_settings().await.expect("loads");
    assert!(
        view.miscellaneous
            .captcha_providers
            .contains(&"none".to_owned())
    );
    assert!(
        view.miscellaneous
            .captcha_providers
            .contains(&"turnstile".to_owned())
    );
    assert!(
        view.miscellaneous
            .avatar_providers
            .contains(&"initials".to_owned())
    );
    assert!(
        view.miscellaneous
            .avatar_providers
            .contains(&"boring-avatars".to_owned())
    );

    let branding = service
        .set_branding(app_settings::BrandingChanges {
            avatar_provider: Some(domain_settings::AvatarProviderSetting::Extension(
                "boring-avatars".into(),
            )),
            ..app_settings::BrandingChanges::default()
        })
        .await
        .expect("extension avatar provider saves");
    assert_eq!(branding.avatar_provider.as_str(), "boring-avatars");
}

#[tokio::test]
async fn default_language_is_a_panel_setting_exposed_in_public_branding() {
    let service = service();
    assert_eq!(
        service
            .public_branding()
            .await
            .expect("loads")
            .default_language,
        "en-US"
    );

    let view = service
        .set_panel_settings(PanelSettingsUpdate {
            default_language: Some("pt-BR".to_owned()),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("valid default language");
    assert_eq!(view.general.default_language, "pt-BR");
    assert_eq!(
        service
            .public_branding()
            .await
            .expect("loads")
            .default_language,
        "pt-BR"
    );

    let refused = service
        .set_panel_settings(PanelSettingsUpdate {
            default_language: Some("xx-XX".to_owned()),
            ..PanelSettingsUpdate::default()
        })
        .await;
    assert!(matches!(
        refused,
        Err(leaf_kernel::error::DomainError::Validation { .. })
    ));
}

#[tokio::test]
async fn display_width_and_navigation_layout_are_exposed_in_public_branding() {
    let service = service();
    let public = service.public_branding().await.expect("loads");
    assert_eq!(public.display_width, domain_settings::DisplayWidth::Normal);
    assert_eq!(
        public.navigation_layout,
        domain_settings::NavigationLayout::Side
    );

    service
        .set_panel_settings(PanelSettingsUpdate {
            display_width: Some(domain_settings::DisplayWidth::Wide),
            navigation_layout: Some(domain_settings::NavigationLayout::Top),
            ..PanelSettingsUpdate::default()
        })
        .await
        .expect("valid layout");
    let public = service.public_branding().await.expect("loads");
    assert_eq!(public.display_width, domain_settings::DisplayWidth::Wide);
    assert_eq!(
        public.navigation_layout,
        domain_settings::NavigationLayout::Top
    );
}
