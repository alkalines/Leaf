//! `SsoService` scenarios from the spec, over fakes for every protocol edge.

use std::sync::Arc;

use app_sso::fakes::{
    FakeOAuthClient, FakeOidcClient, FakeSessionIssuer, FakeWebauthnEngine, FixedSecretKey,
    InMemoryChallengeStore,
};
use app_sso::ports::{OAuthClient, OidcClient, VerifiedAssertion};
use app_sso::{HmacHandoffSigner, SsoPorts, SsoService};
use domain_organizations::fakes::InMemoryOrganizationRepository;
use domain_organizations::{MemberRole, Membership, Organization, OrganizationRepository};
use domain_sso::ProviderKind;
use domain_sso::fakes::{
    InMemoryEmailChangeRepository, InMemoryIdentityProviderRepository,
    InMemoryLinkedIdentityRepository, InMemoryPasskeyRepository,
};
use domain_users::fakes::InMemoryUserRepository;
use domain_users::{Email, PasswordHash, User, UserRepository};
use leaf_kernel::clock::FixedClock;
use leaf_kernel::error::DomainError;
use leaf_kernel::id::{OrganizationId, UserId};

fn at(text: &str) -> jiff::Timestamp {
    text.parse().expect("valid instant")
}

fn user(email: &str) -> User {
    User::new(
        UserId::new(),
        email.parse::<Email>().expect("valid email"),
        PasswordHash::from_encoded("$argon2id$hash").expect("valid hash"),
        false,
    )
}

struct Harness {
    service: SsoService,
    users: Arc<InMemoryUserRepository>,
    organizations: Arc<InMemoryOrganizationRepository>,
    sessions: Arc<FakeSessionIssuer>,
}

fn harness(oidc: Arc<dyn OidcClient>, oauth: Arc<dyn OAuthClient>, users: Vec<User>) -> Harness {
    harness_at(oidc, oauth, users, "2026-12-16T10:00:00Z")
}

fn harness_at(
    oidc: Arc<dyn OidcClient>,
    oauth: Arc<dyn OAuthClient>,
    users: Vec<User>,
    instant: &str,
) -> Harness {
    let users = Arc::new(InMemoryUserRepository::with_users(users));
    let organizations = Arc::new(InMemoryOrganizationRepository::default());
    let providers = Arc::new(InMemoryIdentityProviderRepository::default());
    let identities = Arc::new(InMemoryLinkedIdentityRepository::default());
    let passkeys = Arc::new(InMemoryPasskeyRepository::default());
    let sessions = Arc::new(FakeSessionIssuer::default());
    let clock = Arc::new(FixedClock::new(at(instant)));
    let handoff: Arc<dyn app_sso::HandoffSigner> = Arc::new(HmacHandoffSigner::new(
        Arc::new(FixedSecretKey::new("handoff-secret")),
        clock.clone(),
    ));
    let service = SsoService::new(SsoPorts {
        users: users.clone(),
        organizations: organizations.clone(),
        providers: providers.clone(),
        identities: identities.clone(),
        passkeys: passkeys.clone(),
        email_changes: Arc::new(InMemoryEmailChangeRepository::default()),
        oidc,
        oauth,
        sessions: sessions.clone(),
        handoff,
        clock,
        web: Arc::new(FakeWebauthnEngine),
        challenges: Arc::new(InMemoryChallengeStore::default()),
    });
    Harness {
        service,
        users,
        organizations,
        sessions,
    }
}

fn default_harness(users: Vec<User>) -> Harness {
    harness(
        Arc::new(FakeOidcClient::default()),
        Arc::new(FakeOAuthClient::default()),
        users,
    )
}

fn oidc_input(enabled: bool) -> app_sso::ProviderInput {
    app_sso::ProviderInput {
        id: None,
        kind: ProviderKind::Oidc,
        provider_id: "oidc".to_owned(),
        issuer: Some("https://issuer.example.com".to_owned()),
        client_id: "client-id".to_owned(),
        client_secret: "client-secret".to_owned(),
        scopes: vec!["openid".to_owned(), "email".to_owned()],
        callback_url: "https://panel.example.com/auth/oidc/callback".to_owned(),
        enabled,
        organization_id: None,
    }
}

#[tokio::test]
async fn admin_saves_an_enabled_oidc_provider_with_its_callback() {
    let harness = default_harness(vec![]);
    let saved = harness
        .service
        .save_provider(oidc_input(true))
        .await
        .expect("complete config saves");

    let found = harness
        .service
        .get_provider(saved.id())
        .await
        .expect("lookup succeeds")
        .expect("saved provider is present");
    assert!(found.enabled());
    assert_eq!(
        found.callback_url(),
        "https://panel.example.com/auth/oidc/callback"
    );
}

#[tokio::test]
async fn enabling_oidc_without_issuer_is_422() {
    let harness = default_harness(vec![]);
    let mut input = oidc_input(true);
    input.issuer = None;

    let error = harness
        .service
        .save_provider(input)
        .await
        .expect_err("incomplete config cannot enable");

    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "issuer",
                ..
            }
        ),
        "{error}"
    );
}

#[tokio::test]
async fn oidc_sign_in_creates_then_reuses_the_linked_account() {
    let harness = default_harness(vec![]);
    let saved = harness
        .service
        .save_provider(oidc_input(true))
        .await
        .expect("saves");

    let first = harness
        .service
        .sign_in_with_oidc(saved.id(), "code-1")
        .await
        .expect("first sign-in creates the account");
    assert_eq!(first.email().as_str(), "oidc-user@example.com");
    assert_eq!(first.external_id(), Some("oidc-subject-1"));

    let second = harness
        .service
        .sign_in_with_oidc(saved.id(), "code-2")
        .await
        .expect("second sign-in resolves by subject");
    assert_eq!(second.id(), first.id());
}

#[tokio::test]
async fn oidc_sign_in_by_email_links_the_existing_account() {
    let existing = user("oidc-user@example.com");
    let harness = default_harness(vec![existing.clone()]);

    let linked = harness
        .service
        .list_linked_identities(existing.id())
        .await
        .expect("list succeeds");
    assert_eq!(linked.len(), 0);

    let saved = harness
        .service
        .save_provider(oidc_input(true))
        .await
        .expect("saves");
    let signed_in = harness
        .service
        .sign_in_with_oidc(saved.id(), "code")
        .await
        .expect("sign-in by email");

    assert_eq!(signed_in.id(), existing.id());
    let linked = harness
        .service
        .list_linked_identities(existing.id())
        .await
        .expect("list succeeds");
    assert_eq!(linked.len(), 1);
    assert_eq!(linked[0].subject(), "oidc-subject-1");
}

#[tokio::test]
async fn invalid_oidc_assertion_is_refused() {
    let oidc: Arc<dyn OidcClient> = Arc::new(FakeOidcClient::failing(DomainError::Forbidden));
    let harness = harness(oidc, Arc::new(FakeOAuthClient::default()), vec![]);
    let saved = harness
        .service
        .save_provider(oidc_input(true))
        .await
        .expect("saves");

    let error = harness
        .service
        .sign_in_with_oidc(saved.id(), "bad-code")
        .await
        .expect_err("a forged assertion cannot sign in");

    assert_eq!(error, DomainError::Forbidden);
    assert_eq!(harness.users.list().await.expect("list").len(), 0);
}

#[tokio::test]
async fn social_provider_is_offered_on_sign_in_and_validated() {
    let harness = default_harness(vec![]);

    let mut incomplete = app_sso::ProviderInput {
        id: None,
        kind: ProviderKind::Social,
        provider_id: "google".to_owned(),
        issuer: Some("https://social.example.com".to_owned()),
        client_id: "google-id".to_owned(),
        client_secret: String::new(),
        scopes: vec![],
        callback_url: "https://panel.example.com/auth/google/callback".to_owned(),
        enabled: true,
        organization_id: None,
    };
    let error = harness
        .service
        .save_provider(incomplete.clone())
        .await
        .expect_err("a secret is required to enable");
    assert!(
        matches!(
            error,
            DomainError::Validation {
                field: "client_secret",
                ..
            }
        ),
        "{error}"
    );

    incomplete.client_secret = "google-secret".to_owned();
    let saved = harness
        .service
        .save_provider(incomplete)
        .await
        .expect("complete config saves");

    let offered = harness
        .service
        .list_sign_in_providers()
        .await
        .expect("list succeeds");
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].id(), saved.id());

    let signed_in = harness
        .service
        .sign_in_with_social(saved.id(), "code")
        .await
        .expect("social sign-in creates the account");
    assert_eq!(signed_in.email().as_str(), "social-user@example.com");
}

#[tokio::test]
async fn organization_sso_discovery_redirects_and_falls_back() {
    let member = user("member@acme.example.com");
    let outsider = user("outsider@example.com");
    let organization_id = OrganizationId::new();
    let harness = default_harness(vec![member.clone(), outsider.clone()]);

    harness
        .organizations
        .create(
            &Organization::new(organization_id, "acme", "Acme", None).expect("valid organization"),
        )
        .await
        .expect("create succeeds");
    harness
        .organizations
        .add_member(&Membership::new(
            organization_id,
            member.id(),
            MemberRole::Member,
            at("2026-12-16T09:00:00Z"),
        ))
        .await
        .expect("member added");

    let saved = harness
        .service
        .save_provider(app_sso::ProviderInput {
            id: None,
            kind: ProviderKind::Organization,
            provider_id: "acme-sso".to_owned(),
            issuer: Some("https://idp.acme.example.com".to_owned()),
            client_id: "acme-client".to_owned(),
            client_secret: "acme-secret".to_owned(),
            scopes: vec!["openid".to_owned()],
            callback_url: "https://panel.example.com/auth/sso/callback".to_owned(),
            enabled: true,
            organization_id: Some(organization_id),
        })
        .await
        .expect("org provider saves");

    let redirect = harness
        .service
        .discover("member@acme.example.com")
        .await
        .expect("discovery succeeds")
        .expect("member organization has SSO");
    assert_eq!(redirect.provider_id, saved.id());
    assert_eq!(redirect.organization_id, organization_id);
    assert!(
        redirect.authorize_url.contains("authorize"),
        "{}",
        redirect.authorize_url
    );

    let fallback = harness
        .service
        .discover("outsider@example.com")
        .await
        .expect("discovery succeeds");
    assert_eq!(fallback, None);

    let unknown = harness
        .service
        .discover("nobody@example.com")
        .await
        .expect("discovery succeeds");
    assert_eq!(unknown, None);
}

#[tokio::test]
async fn link_then_sign_in_and_double_link_refused() {
    let owner = user("owner@example.com");
    let other = user("other@example.com");
    let oidc: Arc<dyn OidcClient> = Arc::new(FakeOidcClient::new(VerifiedAssertion {
        subject: "linked-subject".to_owned(),
        email: Some("owner@example.com".to_owned()),
    }));
    let harness = harness(
        oidc,
        Arc::new(FakeOAuthClient::default()),
        vec![owner.clone(), other.clone()],
    );
    let saved = harness
        .service
        .save_provider(oidc_input(true))
        .await
        .expect("saves");

    harness
        .service
        .link_identity(
            owner.id(),
            "oidc",
            VerifiedAssertion {
                subject: "linked-subject".to_owned(),
                email: Some("owner@example.com".to_owned()),
            },
        )
        .await
        .expect("first link succeeds");

    let error = harness
        .service
        .link_identity(
            other.id(),
            "oidc",
            VerifiedAssertion {
                subject: "linked-subject".to_owned(),
                email: None,
            },
        )
        .await
        .expect_err("an identity belongs to one account");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    let signed_in = harness
        .service
        .sign_in_with_oidc(saved.id(), "code")
        .await
        .expect("sign-in through the link");
    assert_eq!(signed_in.id(), owner.id());
}

#[tokio::test]
async fn unlinking_the_only_login_method_without_password_is_refused() {
    let owner = user("owner@example.com");
    let harness = default_harness(vec![owner.clone()]);
    harness
        .service
        .link_identity(
            owner.id(),
            "oidc",
            VerifiedAssertion {
                subject: "only-subject".to_owned(),
                email: None,
            },
        )
        .await
        .expect("link succeeds");

    let error = harness
        .service
        .unlink_identity_with_password_flag(owner.id(), "only-subject", false)
        .await
        .expect_err("the only login method cannot be unlinked");
    assert!(matches!(error, DomainError::Conflict(_)), "{error}");

    harness
        .service
        .unlink_identity_with_password_flag(owner.id(), "only-subject", true)
        .await
        .expect("a password fallback allows unlinking");
    assert_eq!(
        harness
            .service
            .list_linked_identities(owner.id())
            .await
            .expect("list succeeds")
            .len(),
        0
    );
}

#[tokio::test]
async fn handoff_token_logs_the_user_in_and_forgery_is_refused() {
    let owner = user("handoff@example.com");
    let harness = default_harness(vec![owner.clone()]);

    let token = harness
        .service
        .issue_handoff(owner.id())
        .await
        .expect("issue succeeds");
    let (signed_in, session) = harness
        .service
        .redeem_handoff(&token)
        .await
        .expect("a valid handoff logs in");
    assert_eq!(signed_in.id(), owner.id());
    assert_eq!(session, format!("session-{}", owner.id()));
    assert_eq!(harness.sessions.issued_for(), vec![owner.id()]);

    let forged = format!("{token}tampered");
    let error = harness
        .service
        .redeem_handoff(&forged)
        .await
        .expect_err("a forged handoff is refused");
    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn expired_handoff_token_is_refused() {
    let owner = user("handoff@example.com");
    let early = default_harness(vec![owner.clone()]);
    let token = early
        .service
        .issue_handoff(owner.id())
        .await
        .expect("issue succeeds");

    // Same secret, clock six minutes later: past the five-minute TTL.
    let late = harness_at(
        Arc::new(FakeOidcClient::default()),
        Arc::new(FakeOAuthClient::default()),
        vec![owner.clone()],
        "2026-12-16T10:06:00Z",
    );
    let error = late
        .service
        .redeem_handoff(&token)
        .await
        .expect_err("an expired handoff is refused");
    assert_eq!(error, DomainError::Forbidden);
}

#[tokio::test]
async fn console_session_reuses_the_authenticated_session_without_relogin() {
    let owner = user("console@example.com");
    let harness = default_harness(vec![owner.clone()]);

    let session = harness
        .service
        .open_console_session(owner.id())
        .await
        .expect("console session issues");

    assert_eq!(session, format!("session-{}", owner.id()));
    assert_eq!(harness.sessions.issued_for(), vec![owner.id()]);
}

#[tokio::test]
async fn passkey_register_sign_in_remove_and_last_method_refusal() {
    let owner = user("passkey@example.com");
    let harness = default_harness(vec![owner.clone()]);

    let registration = harness
        .service
        .start_passkey_registration(owner.id(), "Laptop")
        .await
        .expect("registration starts");
    let stored = harness
        .service
        .finish_passkey_registration(
            owner.id(),
            &registration.challenge_id,
            "authenticator-response",
            "Laptop",
        )
        .await
        .expect("registration finishes");
    assert_eq!(stored.credential(), "cred:authenticator-response");

    let refusal = harness
        .service
        .remove_passkey_with_password_flag(owner.id(), stored.id(), false)
        .await
        .expect_err("the last login method cannot be removed");
    assert!(matches!(refusal, DomainError::Conflict(_)), "{refusal}");

    let sign_in = harness
        .service
        .start_passkey_sign_in("passkey@example.com")
        .await
        .expect("sign-in starts");
    let signed_in = harness
        .service
        .finish_passkey_sign_in(&sign_in.challenge_id, "cred:authenticator-response")
        .await
        .expect("sign-in finishes");
    assert_eq!(signed_in.id(), owner.id());

    let bad = harness
        .service
        .start_passkey_sign_in("passkey@example.com")
        .await
        .expect("sign-in starts");
    let error = harness
        .service
        .finish_passkey_sign_in(&bad.challenge_id, "bad-response")
        .await
        .expect_err("a forged assertion is refused");
    assert_eq!(error, DomainError::Forbidden);

    harness
        .service
        .remove_passkey_with_password_flag(owner.id(), stored.id(), true)
        .await
        .expect("a password fallback allows removal");
    assert_eq!(
        harness
            .service
            .list_passkeys(owner.id())
            .await
            .expect("list succeeds")
            .len(),
        0
    );
}
