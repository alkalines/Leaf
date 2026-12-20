# Spec Delta

## MODIFIED Requirements

### Requirement: API key management views
Account Security settings SHALL provide a personal API keys card, organization settings SHALL provide an organization API keys card, and the administration area SHALL list keys with owner, scope, creator, and last-used time, allowing creation and revocation. The cards SHALL replace placeholders with metadata lists, create dialogs for name, scope, expiry, and allowed IPs, a one-time secret with copy control, and revoke confirmation. Organization management SHALL require an owner or admin role.

#### Scenario: Placeholder replaced in account settings
- **WHEN** a user opens account Security settings
- **THEN** the live personal API keys card appears and no to-be-constructed placeholder is rendered

#### Scenario: Create key from account settings
- **WHEN** the user creates a key in account settings
- **THEN** the secret is shown once with a copy control and the key appears in the list without its secret

#### Scenario: Revoke key from account settings
- **WHEN** the user revokes a key from the account settings card and confirms
- **THEN** the key stops authenticating requests and shows as revoked

#### Scenario: Placeholder replaced in organization settings
- **WHEN** an organization owner or admin opens organization settings
- **THEN** the live organization API keys card appears and no to-be-constructed placeholder is rendered

#### Scenario: Organization key created
- **WHEN** an organization owner or admin creates a key in organization settings
- **THEN** the key appears as organization-owned, acts on organization resources, and its secret is shown once with a copy control

#### Scenario: Regular member cannot manage organization keys
- **WHEN** a regular organization member opens organization settings or calls the organization key endpoints
- **THEN** organization key controls are not offered and the API refuses creation or revocation with 403

#### Scenario: Admin revokes key
- **WHEN** an administrator revokes a key from the admin view
- **THEN** the key stops authenticating requests and the revocation is audited

#### Scenario: Refusal surfaced
- **WHEN** an offered API key action is refused by the API
- **THEN** the screen shows the API error instead of success
