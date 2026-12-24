# Spec Delta

## MODIFIED Requirements

### Requirement: Node configuration document and deployment

The panel SHALL generate a node's `config.yml` with `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `panel_identity` public keys, `api.bind`, and `system.pki_dir`, redacting the token without node update permission. Rotating the token SHALL invalidate the previous one and revoke the node identity. Node-facing routes SHALL require an E2EE envelope. Creating a node SHALL NOT push before enrollment; updating SHALL push and report a failed push while saving.

#### Scenario: Configuration document

- **WHEN** an administrator requests a node's configuration
- **THEN** the document contains the node's address, ports, base directory, data roots, allowed storage parents, storage locations, and panel identity public keys

#### Scenario: Configuration file

- **WHEN** an administrator requests a node's configuration file
- **THEN** the file contains the node's uuid, token id, token, panel URL, CA certificate, panel identity public keys and fingerprint, control bind address, and PKI directory

#### Scenario: Token redacted

- **WHEN** a user without node update permission reads the configuration document
- **THEN** the token field is redacted

#### Scenario: Deployment command

- **WHEN** an administrator requests the node's generated configuration file
- **THEN** the file includes the panel URL, node identifier, node token, CA certificate, panel identity public keys, control bind address, and PKI directory

#### Scenario: Token rotation

- **WHEN** an administrator rotates the node token
- **THEN** the old token is rejected, the new token is accepted, and the node identity is revoked

#### Scenario: Node authenticates with its token pair

- **WHEN** a node sends its token pair to a node-agent route
- **THEN** the panel refuses it unless the request also carries a valid E2EE envelope; the token pair is accepted only on the enrollment route

#### Scenario: Node authenticates with its E2EE identity

- **WHEN** a node sends an E2EE envelope authenticated by its registered identity to a node-facing route
- **THEN** the panel accepts the request only when the identity is registered for that node and not revoked

#### Scenario: Token-only request refused

- **WHEN** a node sends a node-facing request with only its bearer token and no valid E2EE envelope
- **THEN** the panel refuses the request

#### Scenario: Push failure still saves

- **WHEN** a node update cannot be pushed to an unreachable agent
- **THEN** the update is saved and the response reports the push failure

#### Scenario: Desired configuration applied

- **WHEN** an administrator updates a node's storage locations, data roots, or Incus settings
- **THEN** the panel pushes the desired configuration and the agent applies it and reports the outcome

### Requirement: Node certificate enrollment with the node token

The panel SHALL bind a node's identity public keys and sign its certificate signing request when the request carries the node's valid token pair and public keys, replacing the CSR subject and usage with the node's name and server-auth usage. Enrollment SHALL be repeatable while the token remains valid, and a missing, malformed, mismatched, or rotated token SHALL be refused with 401. The panel SHALL return the signed certificate, its CA certificate, and a panel-signed node identity binding.

#### Scenario: Valid node token enrolls a certificate

- **WHEN** a node posts its CSR and identity public keys with its valid node token pair
- **THEN** the panel returns a node certificate naming the node, the panel CA certificate, and a panel-signed binding of the node's public keys

#### Scenario: Rotated token cannot enroll

- **WHEN** a node posts its CSR with a token that was rotated away
- **THEN** the panel refuses the enrollment with 401

#### Scenario: Node public keys are bound to the node

- **WHEN** a node enrolls with valid identity public keys
- **THEN** the panel stores those public keys bound to the node id and shows their fingerprint to administrators

#### Scenario: Missing identity public keys refused

- **WHEN** an enrollment omits the node's identity public keys
- **THEN** the panel refuses the enrollment

## ADDED Requirements

### Requirement: Node identity revocation

The panel SHALL revoke a node's registered identity public keys when its token is rotated or the node is deleted. A revoked identity SHALL be refused on every node-facing route, and active E2EE sessions for that node SHALL be closed.

#### Scenario: Token rotation revokes identity

- **WHEN** an administrator rotates a node token
- **THEN** the old node identity is refused on node-facing routes and its active sessions are closed

#### Scenario: Node deletion revokes identity

- **WHEN** an administrator deletes a node
- **THEN** its registered identity keys are removed and any envelope signed by them is refused

#### Scenario: Fresh credential allows re-enrollment

- **WHEN** a node enrolls with the rotated token and fresh identity public keys
- **THEN** the panel accepts the new binding
