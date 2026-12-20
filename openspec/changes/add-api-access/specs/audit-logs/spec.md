# Spec Delta

## MODIFIED Requirements

### Requirement: API logs
Every API call authenticated with a logging-enabled administrator credential or an API key SHALL be recorded with the credential or key id, owner, endpoint, redacted parameters, result, client address, and time. An allowlist refusal SHALL be recorded even when logging is disabled, and an allowed call with logging disabled SHALL NOT be recorded. The API log SHALL be listable by credential, key, organization, and time range and SHALL NOT be pruned or deleted through the application.

#### Scenario: API call logged
- **WHEN** a client calls the API with a credential or key that has logging enabled
- **THEN** an API log entry records the call, the credential or key, the owner, and the result

#### Scenario: API key call logged
- **WHEN** a client calls the API with a personal or organization API key
- **THEN** an API log entry records the key, its owner or organization, the endpoint, and the result

#### Scenario: Allowlist refusal logged
- **WHEN** a client calls the API from an address outside the credential's allowlist
- **THEN** the API log records the refused call and the credential even when logging is disabled

#### Scenario: Disabled logging stays quiet
- **WHEN** a credential with logging disabled calls the API from an allowed address
- **THEN** no API log entry is written

#### Scenario: Organization credential scoped
- **WHEN** an organization-owned credential or key reads the API log
- **THEN** only entries for that organization's credentials and keys appear

## ADDED Requirements

### Requirement: Credential and key lifecycle audit
Creating, updating, and revoking administrator API credentials and personal or organization API keys SHALL write audit entries with the actor, owner or organization, credential or key id, action, changed metadata, and outcome. Secrets and hashes SHALL NOT appear in audit entries, application logs, or API responses after creation, and organization key events SHALL appear in the organization audit log.

#### Scenario: Credential lifecycle audited
- **WHEN** a credential is created, updated, or revoked
- **THEN** an audit entry records the actor, credential id, action, changed metadata, and outcome without the secret or hash

#### Scenario: API key lifecycle audited
- **WHEN** a personal or organization API key is created or revoked
- **THEN** an audit entry records the actor, key id, owner or organization, action, and outcome without the secret

#### Scenario: Organization key event in organization log
- **WHEN** an organization API key is created or revoked
- **THEN** the event appears in both the administrator feed and the organization's audit log

#### Scenario: Secret never audited
- **WHEN** a credential or API key secret is shown once at creation
- **THEN** no audit entry, application log, or later read contains the secret or its hash
