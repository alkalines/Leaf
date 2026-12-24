# Spec Delta

## MODIFIED Requirements

### Requirement: The agent serves the protocol over mTLS

The agent SHALL serve its control endpoint over TLS and SHALL accept connections only from clients presenting a certificate from the panel's certificate authority. After the TLS connection, the agent SHALL require a valid E2EE envelope for this node before answering any action; a client without a valid certificate or envelope SHALL be rejected before any action is answered. A readiness probe SHALL answer whether the agent is serving.

#### Scenario: mTLS client accepted

- **WHEN** a client with a certificate from the panel's authority and a valid E2EE envelope reads the node status
- **THEN** the agent answers with the node's status

#### Scenario: Missing envelope refused

- **WHEN** a client with a valid certificate sends an action without a valid E2EE envelope
- **THEN** the agent rejects the request before dispatching any action

#### Scenario: Unauthenticated client rejected

- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any action is answered

#### Scenario: Readiness probe

- **WHEN** the panel probes the agent's readiness
- **THEN** a serving agent answers ready

### Requirement: Signed file transfers
The panel SHALL mint short-lived signed URLs for downloading and uploading files directly to the node, scoped to one instance, one path where applicable, one action, and one node, signed with the panel identity or a per-node derived key, and the agent SHALL verify each URL before touching the filesystem. An expired, altered, reused-for-another-action, or another-node URL SHALL be rejected by the agent.

#### Scenario: Download URL works
- **WHEN** a client fetches a signed download URL before expiry
- **THEN** the file's bytes are returned

#### Scenario: Expired URL rejected
- **WHEN** the URL is used after expiry
- **THEN** the node refuses the request

#### Scenario: Wrong action rejected
- **WHEN** an upload URL is used to download
- **THEN** the node refuses the request

#### Scenario: Another node's URL rejected
- **WHEN** a URL signed for another node is presented to this node
- **THEN** the node refuses the request

### Requirement: Transfer operations
The agent SHALL export an instance for transfer to another node and import an exported instance on the receiving node, streaming progress and reporting failure with the reason. The agent SHALL cancel an in-progress transfer on request, stopping the export or import and discarding partial state. A transfer credential SHALL be scoped to one instance and the source and target nodes, signed by the panel identity, and SHALL expire.

#### Scenario: Export and import
- **WHEN** a node exports a server and another node imports it
- **THEN** the server exists on the target node with its files and configuration

#### Scenario: Export fails
- **WHEN** the source node cannot export the instance
- **THEN** it reports failure with the reason

#### Scenario: Credential expiry
- **WHEN** an import uses an expired transfer credential
- **THEN** the node refuses the request

#### Scenario: Foreign node pair rejected
- **WHEN** a transfer credential names another source or target node
- **THEN** the node refuses the credential

#### Scenario: Transfer cancelled
- **WHEN** the panel asks the node to cancel an in-progress transfer
- **THEN** the node stops the transfer and discards partial state

### Requirement: Panel relay connections

The node's data port SHALL accept the panel's E2EE session as an alternative to a browser ticket, for console and file relay connections only. The panel SHALL present a valid E2EE session authenticated by its pinned identity; the panel's TLS client certificate alone SHALL NOT authorize relay access. A connection with neither a valid ticket nor a valid panel E2EE session SHALL be refused.

#### Scenario: Panel relays with its certificate

- **WHEN** the panel opens a console or file stream to the node's data port with its client certificate and a valid E2EE session
- **THEN** the node accepts the connection for that instance and action

#### Scenario: Panel certificate alone refused

- **WHEN** a client presents the panel's TLS client certificate without a valid E2EE session
- **THEN** the node refuses the connection

#### Scenario: Other certificate refused

- **WHEN** a client presents a certificate that is not the panel's, or an E2EE session signed by a non-panel key
- **THEN** the node refuses the connection
