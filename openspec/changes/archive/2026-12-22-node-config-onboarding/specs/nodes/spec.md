# Spec Delta

## MODIFIED Requirements

### Requirement: Node configuration document and deployment

The panel SHALL generate a node's `config.yml` with `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind`, and `system.pki_dir`, and SHALL redact the token for callers without node update permission. Rotating the token SHALL invalidate the previous one. Node-facing routes SHALL require `Authorization: Bearer <token_id>.<token>`. Creating a node SHALL NOT push before enrollment; updating SHALL push desired configuration and report a failed push while saving the change.

#### Scenario: Configuration document

- **WHEN** an administrator requests a node's configuration
- **THEN** the document contains the node's address, ports, base directory, data roots, allowed storage parents, and storage locations

#### Scenario: Configuration file

- **WHEN** an administrator requests a node's configuration file
- **THEN** the file contains the node's uuid, token id, token, panel URL, CA certificate, control bind address, and PKI directory

#### Scenario: Token redacted

- **WHEN** a user without node update permission reads the configuration document
- **THEN** the token field is redacted

#### Scenario: Deployment command

- **WHEN** an administrator requests the node's generated configuration file
- **THEN** the file includes the panel URL, node identifier, node token, CA certificate, control bind address, and PKI directory

#### Scenario: Token rotation

- **WHEN** an administrator rotates the node token
- **THEN** the old token is rejected and the new token is accepted

#### Scenario: Node authenticates with its token pair

- **WHEN** a node sends `Authorization: Bearer <token_id>.<token>` to a node-agent route
- **THEN** the panel accepts the request only when the token id names that node and the secret matches its stored token

#### Scenario: Push failure still saves

- **WHEN** a node update cannot be pushed to an unreachable agent
- **THEN** the update is saved and the response reports the push failure

#### Scenario: Desired configuration applied

- **WHEN** an administrator updates a node's storage locations, data roots, or Incus settings
- **THEN** the panel pushes the desired configuration and the agent applies it and reports the outcome

## ADDED Requirements

### Requirement: Node certificate enrollment with the node token

The panel SHALL sign a node's certificate signing request when the request carries the node's valid token pair, replacing the CSR subject and usage with the node's name and server-auth usage. Enrollment SHALL be repeatable while the token remains valid, and a request with a missing, malformed, mismatched, or rotated token SHALL be refused with 401. The panel SHALL return the signed certificate and its CA certificate.

#### Scenario: Valid node token enrolls a certificate

- **WHEN** a node posts its CSR with its valid node token pair
- **THEN** the panel returns a node certificate naming the node and the panel CA certificate

#### Scenario: Rotated token cannot enroll

- **WHEN** a node posts its CSR with a token that was rotated away
- **THEN** the panel refuses the request with 401

### Requirement: Fresh panel has no preconfigured resources

A fresh panel SHALL contain no nodes, IP groups, storage pools, or allocations. Only the installation defaults already specified for the Root Admin role, email templates, and panel settings SHALL be created.

#### Scenario: Fresh database has no nodes or network resources

- **WHEN** a fresh panel database is migrated and started
- **THEN** the node, IP pool, storage pool, and allocation lists are empty

#### Scenario: Dev stack starts unconfigured

- **WHEN** the dev stack starts against a clean database
- **THEN** the panel lists no nodes, IP groups, storage pools, or allocations until an administrator creates them
