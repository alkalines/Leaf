# SSO Specification

## Purpose

External identity providers for sign-in: generic OIDC, social OAuth, organization SSO discovery, and signed session handoff.

## Requirements

### Requirement: Generic OIDC provider
An administrator SHALL configure one generic OpenID Connect provider with an issuer, client id, client secret, scopes, and callback URL. Enabling the provider without the required fields SHALL be rejected with 422. Users SHALL sign in or link their account through the configured provider.

#### Scenario: OIDC sign-in
- **WHEN** a user signs in through the configured OIDC provider
- **THEN** the user is authenticated as the matching account

#### Scenario: Incomplete configuration rejected
- **WHEN** an administrator enables OIDC without an issuer, client id, or client secret
- **THEN** the response is 422

#### Scenario: Provider assertion verified
- **WHEN** a provider returns an assertion with an invalid signature or expired token
- **THEN** the sign-in is refused

### Requirement: Social OAuth providers
Panel-wide social OAuth and OIDC providers SHALL be configured from Settings > Authentication, which SHALL list only providers without an organization scope and SHALL NOT show organization-scoped SSO providers. Enabled providers SHALL appear on the sign-in view. Enabling a provider without a client id and secret SHALL be rejected with 422.

#### Scenario: Provider offered on sign-in
- **WHEN** an administrator saves a valid social provider configuration on Authentication
- **THEN** the provider appears on the sign-in view

#### Scenario: Incomplete configuration rejected
- **WHEN** an administrator enables a social provider without a client id or client secret
- **THEN** the response is 422

#### Scenario: Authentication lists only panel-wide providers
- **WHEN** an administrator opens Authentication
- **THEN** panel-wide social and OIDC providers appear and organization-scoped SSO providers do not

### Requirement: Organization SSO discovery
The sign-in view SHALL keep the standard email-or-username and password form as its default path and SHALL offer a dedicated "Sign in with SSO" action. Choosing that action SHALL ask for an email, discover whether the email's organization has an SSO provider, and redirect when one exists; otherwise it SHALL report that no SSO provider applies. The standard form SHALL NOT call SSO discovery.

#### Scenario: Email with SSO redirects
- **WHEN** a user chooses "Sign in with SSO" and submits an email whose organization has SSO configured
- **THEN** the interface calls SSO discovery and redirects to the identity provider

#### Scenario: Email without SSO falls back
- **WHEN** a user chooses "Sign in with SSO" and submits an email with no organization SSO
- **THEN** the interface stays on the SSO step and reports that no SSO provider applies

#### Scenario: Standard sign-in does not call discovery
- **WHEN** a user submits an email and password on the standard sign-in form
- **THEN** the panel logs in with the password and does not call SSO discovery

### Requirement: Identity linking
A signed-in user SHALL link and unlink an external identity to their account. Linking SHALL refuse an identity already linked to another account and SHALL refuse unlinking the only login method when no password fallback exists.

#### Scenario: Link and later sign in
- **WHEN** a user links a provider identity and later signs in through it
- **THEN** the sign-in authenticates as that user

#### Scenario: Identity already linked refused
- **WHEN** a user tries to link an identity already linked to another account
- **THEN** the link is refused

### Requirement: Signed session handoff
An external system SHALL log a user in through a signed, expiring token. A token past its expiry or with an invalid signature SHALL be refused. An authenticated panel session SHALL open a server console without a second login.

#### Scenario: Handoff token accepted
- **WHEN** a valid unexpired handoff token is presented
- **THEN** the user is logged in

#### Scenario: Forged or expired token refused
- **WHEN** a handoff token with an invalid signature or past expiry is presented
- **THEN** the login is refused

### Requirement: SSO administration
Organization-scoped OIDC providers SHALL be configured in organization settings and SHALL NOT appear in Panel Settings or Authentication. Panel Settings SHALL NOT expose authentication provider configuration. Provider forms SHALL carry provider id, issuer, client id, client secret, callback URL, scopes, and enabled state.

#### Scenario: Admin configures provider
- **WHEN** an administrator saves a provider configuration
- **THEN** the provider appears as enabled with its callback URL

#### Scenario: Organization SSO is configured in organization settings
- **WHEN** an organization manager opens organization settings
- **THEN** organization-scoped SSO providers are listed and can be added there and do not appear on the Authentication screen

#### Scenario: Admin manages organization SSO from Organizations
- **WHEN** an administrator opens an organization's inspect sheet on the admin Organizations screen
- **THEN** the organization's SSO providers are listed there and adding a provider saves it with that organization scope

#### Scenario: Panel Settings has no authentication providers
- **WHEN** an administrator opens Panel Settings
- **THEN** no authentication provider table or form renders

### Requirement: LDAP directory authentication
LDAP directory authentication SHALL be configured from Settings > Authentication alongside social providers. The Authentication screen SHALL show an LDAP directory card with enabled state, server, port, bind DN, bind password, user search base, and TLS.

#### Scenario: LDAP card on Authentication
- **WHEN** an administrator with SSO view permission opens Authentication
- **THEN** the LDAP directory card renders with the stored LDAP configuration

#### Scenario: LDAP configuration saves
- **WHEN** an administrator saves the LDAP directory configuration
- **THEN** the LDAP settings request persists the directory configuration
