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
An administrator SHALL enable one or more social OAuth providers, each with a client id, client secret, and callback URL. Enabled providers SHALL appear on the sign-in view. Enabling a provider without a client id and secret SHALL be rejected with 422.

#### Scenario: Provider offered on sign-in
- **WHEN** an administrator saves a valid social provider configuration
- **THEN** the provider appears on the sign-in view

#### Scenario: Incomplete configuration rejected
- **WHEN** an administrator enables a social provider without a client id or client secret
- **THEN** the response is 422

### Requirement: Organization SSO discovery
The sign-in view SHALL accept an email first, discover whether the email's organization has an SSO provider configured, and redirect to the identity provider when one exists; otherwise it SHALL show the available password and other sign-in methods.

#### Scenario: Email with SSO redirects
- **WHEN** a user submits an email whose organization has SSO configured
- **THEN** the interface redirects to the identity provider

#### Scenario: Email without SSO falls back
- **WHEN** a user submits an email with no organization SSO
- **THEN** the password and other sign-in methods are shown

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
The admin general or authentication settings SHALL let an administrator configure OIDC, social providers, and organization SSO providers, showing enabled providers and their callback URLs.

#### Scenario: Admin configures provider
- **WHEN** an administrator saves a provider configuration
- **THEN** the provider appears as enabled with its callback URL
