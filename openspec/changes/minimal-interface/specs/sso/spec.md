# Spec Delta

## MODIFIED Requirements

### Requirement: Social OAuth providers
Panel-wide social OAuth and OIDC providers SHALL be configured from Settings > Social Logins, which SHALL list only providers without an organization scope and SHALL NOT show organization-scoped SSO providers. Enabled providers SHALL appear on the sign-in view. Enabling a provider without a client id and secret SHALL be rejected with 422.

#### Scenario: Provider offered on sign-in
- **WHEN** an administrator saves a valid social provider configuration on Social Logins
- **THEN** the provider appears on the sign-in view

#### Scenario: Incomplete configuration rejected
- **WHEN** an administrator enables a social provider without a client id or client secret
- **THEN** the response is 422

#### Scenario: Social Logins lists only panel-wide providers
- **WHEN** an administrator opens Social Logins
- **THEN** panel-wide social and OIDC providers appear and organization-scoped SSO providers do not

### Requirement: Organization SSO discovery
The sign-in view SHALL accept an email or username first. For an email it SHALL discover whether the email's organization has an SSO provider configured and redirect to the identity provider when one exists; otherwise it SHALL show the password field and the available other sign-in methods. A username SHALL go straight to the password step.

#### Scenario: Email with SSO redirects
- **WHEN** a user submits an email whose organization has SSO configured
- **THEN** the interface redirects to the identity provider without showing the password field

#### Scenario: Email without SSO falls back
- **WHEN** a user submits an email with no organization SSO
- **THEN** the password field and other sign-in methods are shown

#### Scenario: Username skips discovery
- **WHEN** a user submits a username without an email domain
- **THEN** the interface goes straight to the password step without calling SSO discovery

### Requirement: SSO administration
Organization-scoped OIDC providers SHALL be configured in organization settings and SHALL NOT appear in Panel Settings or Social Logins. Panel Settings SHALL NOT expose authentication provider configuration. Provider forms SHALL carry provider id, issuer, client id, client secret, callback URL, scopes, and enabled state.

#### Scenario: Admin configures provider
- **WHEN** an administrator saves a provider configuration
- **THEN** the provider appears as enabled with its callback URL

#### Scenario: Organization SSO is configured in organization settings
- **WHEN** an organization manager opens organization settings
- **THEN** organization-scoped SSO providers are listed and can be added there and do not appear on the Social Logins screen

#### Scenario: Admin manages organization SSO from Organizations
- **WHEN** an administrator opens an organization's inspect sheet on the admin Organizations screen
- **THEN** the organization's SSO providers are listed there and adding a provider saves it with that organization scope

#### Scenario: Panel Settings has no authentication providers
- **WHEN** an administrator opens Panel Settings
- **THEN** no authentication provider table or form renders
