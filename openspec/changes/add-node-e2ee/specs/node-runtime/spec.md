# Spec Delta

## MODIFIED Requirements

### Requirement: Node agent enrolls and fetches its desired configuration

On startup the agent SHALL generate its identity keys when absent, enroll with its `config.yml` token when no certificate exists, verify the panel-signed binding against the pinned panel identity, write certificate, keys, and CA to its PKI directory, serve its control endpoint over mTLS, and fetch and apply its desired configuration over E2EE. The token pair SHALL bootstrap enrollment and authenticate Wings to the local shim; panel-facing calls SHALL use the node E2EE identity.

#### Scenario: Fresh node enrolls from config.yml

- **WHEN** the agent starts with a `config.yml` from the panel and no certificate material
- **THEN** it generates identity keys, posts a CSR and its public keys with its node token, verifies the panel-signed binding, writes the certificate, keys, and CA, and serves its control endpoint over mTLS

#### Scenario: Agent fetches desired configuration

- **WHEN** the node enrollment succeeds
- **THEN** the agent fetches its desired configuration over E2EE from the panel and applies it

#### Scenario: Wings and panel calls use the node token

- **WHEN** the agent renders Wings' configuration or reports activity or SFTP authentication to the panel
- **THEN** Wings' token stays local to the shim and panel-facing calls use the node E2EE identity

#### Scenario: Panel CA mismatch is refused

- **WHEN** the panel's enrollment response carries a CA certificate or signed binding different from the node's pinned panel identity
- **THEN** the agent refuses the enrollment and does not serve the control endpoint

#### Scenario: Node private keys stay local

- **WHEN** the agent writes its identity keys to its PKI directory
- **THEN** the private keys have owner-only permissions and are never sent to the panel

### Requirement: Node data port

The agent SHALL serve a browser-reachable data port that carries console text, VNC and file download and upload, accepts a single-use browser ticket the node minted or the panel's E2EE session for relay, and never serves an action. The data port SHALL serve TLS with the configured certificate, or bind loopback behind a terminator or tunnel. The control port SHALL stay reachable only by the panel over mTLS with a valid E2EE envelope.

#### Scenario: Browser reaches the node directly

- **WHEN** a browser opens a console with a ticket from the panel
- **THEN** the console bytes travel between the browser and the node's data port without crossing the panel

#### Scenario: Data port refuses an action

- **WHEN** a client posts an action to the data port
- **THEN** the node refuses it

#### Scenario: Panel relay uses an E2EE session

- **WHEN** the panel opens a relay stream to the data port with a valid E2EE session
- **THEN** the node accepts it for that instance and action

#### Scenario: Panel certificate alone refused

- **WHEN** a client presents the panel's TLS certificate without a valid E2EE session
- **THEN** the node refuses the relay connection

## ADDED Requirements

### Requirement: Node agent uses E2EE on every panel call

The agent SHALL serve and call the panel with E2EE envelopes on every panel-facing surface, including control actions, enrollment, desired configuration, reset, activity, `/api/remote/*`, backup and transfer reports, SFTP forwarding, and data-port relay. The agent SHALL refuse token-only or mTLS-only application requests and SHALL pin the panel identity public keys from its configuration.

#### Scenario: Outbound panel call uses E2EE

- **WHEN** the agent reports activity or fetches configuration from the panel
- **THEN** the request carries an E2EE envelope authenticated by the node identity

#### Scenario: Inbound request without envelope refused

- **WHEN** the control endpoint receives a valid mTLS connection without a valid E2EE envelope
- **THEN** the agent refuses the request

#### Scenario: Panel identity pinned at startup

- **WHEN** the agent starts with a node configuration
- **THEN** it loads the pinned panel identity public keys and refuses sessions signed by another key

#### Scenario: No plaintext fallback

- **WHEN** E2EE session negotiation fails
- **THEN** the agent does not fall back to a bearer token or plaintext request
