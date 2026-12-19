//! Service-level scenarios for the branding and themes specs.

use std::sync::Arc;

use app_settings::{
    AssetValidator, BrandingChanges, ImageAssetValidator, SettingsService, effective_theme,
    resolve_appearance,
};
use domain_settings::fakes::InMemorySettingsRepository;
use domain_settings::{
    ATTRIBUTION_TEXT, AvatarProviderSetting, PROJECT_REPOSITORY_URL, SettingsRepository, ThemeMode,
};
use leaf_kernel::error::DomainError;

fn service_over(repo: &Arc<InMemorySettingsRepository>) -> SettingsService {
    let port: Arc<dyn SettingsRepository> = repo.clone();
    SettingsService::new(port)
}

fn fresh_service() -> (SettingsService, Arc<InMemorySettingsRepository>) {
    let repo = Arc::new(InMemorySettingsRepository::default());
    (service_over(&repo), repo)
}

const SMALL_PNG: &str = "data:image/png;base64,aGVsbG8=";

#[tokio::test]
async fn site_name_and_logo_are_applied_and_persist() {
    let (service, repo) = fresh_service();

    let view = service
        .set_branding(BrandingChanges {
            site_name: Some("Leaf Hosting".to_owned()),
            logo: Some(Some(SMALL_PNG.to_owned())),
            ..BrandingChanges::default()
        })
        .await
        .expect("valid branding saves");

    assert_eq!(view.site_name, "Leaf Hosting");
    assert_eq!(view.logo.as_deref(), Some(SMALL_PNG));

    // A fresh service over the same repository sees the saved values.
    let reloaded = service_over(&repo).branding().await.expect("reloads");
    assert_eq!(reloaded.site_name, "Leaf Hosting");
    assert_eq!(reloaded.logo.as_deref(), Some(SMALL_PNG));
}

#[tokio::test]
async fn invalid_logo_is_rejected_and_previous_logo_remains() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            logo: Some(Some(SMALL_PNG.to_owned())),
            ..BrandingChanges::default()
        })
        .await
        .expect("valid logo saves");

    for bad in [
        // Unsupported image type.
        "data:image/gif;base64,aGVsbG8=".to_owned(),
        // Not base64 at all.
        "data:image/png;base64,!!!not-base64!!!".to_owned(),
        // Arbitrary schemes are not assets.
        "javascript:alert(1)".to_owned(),
        // Empty string is not a way to clear; Some(None) is.
        String::new(),
        // Over the 512 KiB decoded limit (700_000 chars -> 525_000 bytes).
        format!("data:image/png;base64,{}", "A".repeat(700_000)),
    ] {
        let error = service
            .set_branding(BrandingChanges {
                logo: Some(Some(bad)),
                ..BrandingChanges::default()
            })
            .await
            .expect_err("invalid logo must be refused");

        assert!(
            matches!(error, DomainError::Validation { .. }),
            "expected validation error, got {error:?}"
        );
        assert_eq!(
            service
                .branding()
                .await
                .expect("still loads")
                .logo
                .as_deref(),
            Some(SMALL_PNG),
            "previous logo must remain after a rejected upload"
        );
    }
}

#[tokio::test]
async fn accepted_asset_forms_cover_urls_and_relative_paths() {
    let validator = ImageAssetValidator;
    for good in [
        "data:image/jpeg;base64,aGVsbG8=",
        "data:image/svg+xml;base64,aGVsbG8=",
        "https://example.com/logo.png",
        "http://example.com/favicon.ico",
        "/assets/logo.png",
    ] {
        validator
            .validate("logo", good)
            .await
            .expect("supported asset reference");
    }
    for bad in [
        "data:image/png,aGVsbG8=",
        "data:text/html;base64,aGVsbG8=",
        "ftp://example.com/logo.png",
        "logo.png",
        "/other/logo.png",
        "https://",
    ] {
        let error = validator
            .validate("logo", bad)
            .await
            .expect_err("unsupported asset reference");
        assert!(
            matches!(error, DomainError::Validation { .. }),
            "{bad}: {error:?}"
        );
    }
}

#[tokio::test]
async fn blank_site_name_and_bad_colors_keep_previous_values() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            site_name: Some("Leaf Hosting".to_owned()),
            primary_color: Some("#112233".to_owned()),
            accent_color: Some("#445566".to_owned()),
            ..BrandingChanges::default()
        })
        .await
        .expect("valid settings save");

    for changes in [
        BrandingChanges {
            site_name: Some("   ".to_owned()),
            ..BrandingChanges::default()
        },
        BrandingChanges {
            primary_color: Some("red".into()),
            ..BrandingChanges::default()
        },
        BrandingChanges {
            accent_color: Some("#12345".into()),
            ..BrandingChanges::default()
        },
        BrandingChanges {
            accent_color: Some("#1234567".into()),
            ..BrandingChanges::default()
        },
    ] {
        assert!(matches!(
            service
                .set_branding(changes)
                .await
                .expect_err("invalid value"),
            DomainError::Validation { .. }
        ));
    }

    let view = service.branding().await.expect("loads");
    assert_eq!(view.site_name, "Leaf Hosting");
    assert_eq!(view.primary_color, "#112233");
    assert_eq!(view.accent_color, "#445566");
}

#[tokio::test]
async fn favicon_and_accent_are_applied() {
    let (service, repo) = fresh_service();

    service
        .set_branding(BrandingChanges {
            favicon: Some(Some("/assets/favicon.ico".to_owned())),
            accent_color: Some("#ff5500".to_owned()),
            ..BrandingChanges::default()
        })
        .await
        .expect("valid settings save");

    let reloaded = service_over(&repo).branding().await.expect("reloads");
    assert_eq!(reloaded.favicon.as_deref(), Some("/assets/favicon.ico"));
    assert_eq!(reloaded.accent_color, "#ff5500");
}

#[tokio::test]
async fn disabling_both_modes_or_the_default_mode_is_refused_atomically() {
    let (service, _repo) = fresh_service();

    let both_off = service
        .set_branding(BrandingChanges {
            light_enabled: Some(false),
            dark_enabled: Some(false),
            ..BrandingChanges::default()
        })
        .await
        .expect_err("both modes off is invalid");
    assert!(matches!(both_off, DomainError::Validation { .. }));

    service
        .set_branding(BrandingChanges {
            default_theme: Some(ThemeMode::Dark),
            ..BrandingChanges::default()
        })
        .await
        .expect("dark default saves");
    let disable_default = service
        .set_branding(BrandingChanges {
            dark_enabled: Some(false),
            ..BrandingChanges::default()
        })
        .await
        .expect_err("disabling the default mode is invalid");
    assert!(matches!(disable_default, DomainError::Validation { .. }));

    let view = service.branding().await.expect("loads");
    assert!(view.light_enabled && view.dark_enabled);
    assert_eq!(view.default_theme, ThemeMode::Dark);
}

#[tokio::test]
async fn attribution_is_shown_by_default_and_still_reported_when_hidden() {
    let (service, _repo) = fresh_service();

    let shown = service.attribution().await.expect("loads");
    assert!(shown.visible);
    assert_eq!(shown.text, ATTRIBUTION_TEXT);
    assert_eq!(shown.url, PROJECT_REPOSITORY_URL);

    service
        .set_branding(BrandingChanges {
            attribution_visible: Some(false),
            ..BrandingChanges::default()
        })
        .await
        .expect("hiding saves");

    let hidden = service.attribution().await.expect("loads");
    assert!(!hidden.visible, "footer omits the attribution");
    assert_eq!(hidden.text, ATTRIBUTION_TEXT, "metadata still reports it");
    assert_eq!(hidden.url, PROJECT_REPOSITORY_URL);

    let public = service.public_branding().await.expect("loads");
    assert!(!public.attribution.visible);
    assert_eq!(public.attribution.text, ATTRIBUTION_TEXT);
    assert_eq!(public.attribution.url, PROJECT_REPOSITORY_URL);
}

#[tokio::test]
async fn public_branding_serves_the_sign_in_subset_without_auth() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            site_name: Some("Leaf Hosting".into()),
            logo: Some(Some("/assets/logo.png".into())),
            favicon: Some(Some("/assets/favicon.ico".into())),
            primary_color: Some("#112233".into()),
            accent_color: Some("#445566".into()),
            default_theme: Some(ThemeMode::Dark),
            forced_theme: Some(None),
            ..BrandingChanges::default()
        })
        .await
        .expect("valid settings save");

    let public = service.public_branding().await.expect("loads");
    assert_eq!(public.site_name, "Leaf Hosting");
    assert_eq!(public.logo.as_deref(), Some("/assets/logo.png"));
    assert_eq!(public.favicon.as_deref(), Some("/assets/favicon.ico"));
    assert_eq!(public.primary_color, "#112233");
    assert_eq!(public.accent_color, "#445566");
    assert_eq!(public.default_theme, ThemeMode::Dark);
    assert_eq!(public.forced_theme, None);
    assert!(public.light_enabled && public.dark_enabled);
    assert!(public.attribution.visible);
    assert_eq!(public.display_width, domain_settings::DisplayWidth::Normal);
    assert_eq!(
        public.navigation_layout,
        domain_settings::NavigationLayout::Side
    );

    service
        .set_branding(BrandingChanges {
            forced_theme: Some(Some(ThemeMode::Dark)),
            ..BrandingChanges::default()
        })
        .await
        .expect("force saves");
    let public = service.public_branding().await.expect("loads");
    assert_eq!(public.forced_theme, Some(ThemeMode::Dark));
}

#[tokio::test]
async fn installation_default_applies_without_a_user_choice() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            default_theme: Some(ThemeMode::Dark),
            ..BrandingChanges::default()
        })
        .await
        .expect("saves");

    assert_eq!(
        service.effective_theme(None).await.expect("resolves"),
        ThemeMode::Dark
    );
}

#[tokio::test]
async fn user_choice_overrides_the_default() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            default_theme: Some(ThemeMode::Light),
            ..BrandingChanges::default()
        })
        .await
        .expect("saves");

    assert_eq!(
        service
            .effective_theme(Some(ThemeMode::Dark))
            .await
            .expect("resolves"),
        ThemeMode::Dark
    );
}

#[tokio::test]
async fn forced_mode_wins_over_user_choice() {
    let (service, _repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            forced_theme: Some(Some(ThemeMode::Dark)),
            ..BrandingChanges::default()
        })
        .await
        .expect("saves");

    assert_eq!(
        service
            .effective_theme(Some(ThemeMode::Light))
            .await
            .expect("resolves"),
        ThemeMode::Dark
    );
    assert_eq!(
        service.effective_theme(None).await.expect("resolves"),
        ThemeMode::Dark
    );
}

#[tokio::test]
async fn disabled_mode_falls_back_to_an_enabled_mode() {
    let (service, repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            default_theme: Some(ThemeMode::Light),
            dark_enabled: Some(false),
            ..BrandingChanges::default()
        })
        .await
        .expect("saves");

    // The user's previously saved dark choice must not be applied.
    assert_eq!(
        service
            .effective_theme(Some(ThemeMode::Dark))
            .await
            .expect("resolves"),
        ThemeMode::Light
    );

    let branding = repo.load_branding().await.expect("loads");
    assert_eq!(
        effective_theme(Some(ThemeMode::Dark), &branding),
        ThemeMode::Light
    );
    assert_eq!(
        resolve_appearance(Some(ThemeMode::Dark), &branding),
        ThemeMode::Light
    );
}

#[tokio::test]
async fn saved_preference_resolves_the_same_after_reload_and_for_anonymous_visitors() {
    let (service, repo) = fresh_service();
    service
        .set_branding(BrandingChanges {
            default_theme: Some(ThemeMode::Light),
            ..BrandingChanges::default()
        })
        .await
        .expect("saves");

    // Signed-in: the stored profile appearance is passed through resolution
    // and survives a reload (fresh service over the same repository).
    let first = service_over(&repo)
        .effective_theme(Some(ThemeMode::Dark))
        .await
        .expect("resolves");
    let after_reload = service_over(&repo)
        .effective_theme(Some(ThemeMode::Dark))
        .await
        .expect("resolves");
    assert_eq!(first, ThemeMode::Dark);
    assert_eq!(after_reload, first);

    // Anonymous: the device-local choice resolves through the same helper.
    let branding = repo.load_branding().await.expect("loads");
    assert_eq!(
        resolve_appearance(Some(ThemeMode::Dark), &branding),
        ThemeMode::Dark
    );

    // System stays system here; the client maps it to the OS preference.
    assert_eq!(
        resolve_appearance(Some(ThemeMode::System), &branding),
        ThemeMode::System
    );
}

#[tokio::test]
async fn uploads_are_refused_unless_the_provider_is_uploads() {
    let (service, _repo) = fresh_service();

    assert_eq!(
        service.avatar_provider().await.expect("loads"),
        AvatarProviderSetting::Initials
    );
    assert!(matches!(
        service
            .assert_uploads_allowed()
            .await
            .expect_err("uploads refused"),
        DomainError::Validation { .. }
    ));

    service
        .set_branding(BrandingChanges {
            avatar_provider: Some(AvatarProviderSetting::Uploads),
            ..BrandingChanges::default()
        })
        .await
        .expect("provider change saves");
    assert_eq!(
        service.avatar_provider().await.expect("loads"),
        AvatarProviderSetting::Uploads
    );
    service
        .assert_uploads_allowed()
        .await
        .expect("uploads allowed");

    service
        .set_branding(BrandingChanges {
            avatar_provider: Some(AvatarProviderSetting::Gravatar),
            ..BrandingChanges::default()
        })
        .await
        .expect("provider change saves");
    assert!(service.assert_uploads_allowed().await.is_err());
}
