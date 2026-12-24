# Spec Delta

## MODIFIED Requirements

### Requirement: Real-provider agent runs in the node container

The real-provider agent SHALL run inside the node container, reach Incus through the mounted socket and Wings on loopback, start only the agent, and start Wings as a supervised child. The agent SHALL read its node configuration from `/etc/leaf/config.yml` or `AGENT_CONFIG_PATH`/`--config`, failing startup with a message naming the path when it is missing.

#### Scenario: Agent serves real providers from the container

- **WHEN** the node container is up with a valid node configuration
- **THEN** the agent serves its control endpoint with the Incus and Wings providers registered, and the panel connects to it over mTLS

#### Scenario: Agent starts Wings

- **WHEN** the node container starts with a valid node configuration
- **THEN** the agent starts the Wings fork against the shim it serves

#### Scenario: Missing node configuration fails clearly

- **WHEN** the agent starts without a node configuration file
- **THEN** it exits with an error naming the expected file path and the panel step that creates it

#### Scenario: Agent and Wings logs reach Docker

- **WHEN** the node container runs and either the agent or Wings writes a log line
- **THEN** the line appears in the node container's Docker log stream without a file redirect

#### Scenario: Stopping the container stops both processes

- **WHEN** the node container receives a stop signal
- **THEN** the agent stops Wings and exits

### Requirement: Node is reachable from the panel and its Incus is reachable from the host

The node container SHALL be reachable from the panel only through the agent's control endpoint over mTLS and from browsers only through the data port with a ticket. It SHALL NOT run Incus, mount the host Incus socket, and keep Wings and the Incus API on loopback. The agent SHALL verify the panel client certificate against the CA pinned in its node configuration.

#### Scenario: Panel reaches the real node

- **WHEN** the panel calls the node's control endpoint
- **THEN** the real-provider agent in the node container answers over mTLS with the certificate issued for the node

#### Scenario: Node rejects a panel with another CA

- **WHEN** a client presents a certificate signed by a CA other than the one in the node configuration
- **THEN** the node refuses the connection

#### Scenario: Node uses the host Incus socket

- **WHEN** the node container is up
- **THEN** the agent lists instances from the host Incus daemon and no Incus daemon runs inside the container

#### Scenario: Node WebUI is reachable from the host

- **WHEN** the host Incus daemon is running
- **THEN** its HTTPS API answers on the host loopback and `just node-webui` configures the host's WebUI remote

#### Scenario: Node internals are not published

- **WHEN** the node container is up
- **THEN** Wings, the host Incus HTTPS API, and the agent's control port are reachable only on the host's loopback, and the agent's data port is the only listener the node publishes

### Requirement: Node agent renders the Wings configuration

The agent SHALL render the Wings configuration from the node configuration the panel pushes — the node's data roots, the loopback API address, the shim as the panel remote, and the node token pair as Wings' `token_id` and `token` — write it where Wings reads it, and restart Wings when the rendered configuration changes. No Wings configuration file SHALL need hand editing on a node.

#### Scenario: Wings configuration written from the node configuration

- **WHEN** the panel pushes a node configuration naming a data root
- **THEN** the agent writes the Wings configuration naming that root and starts Wings with it

#### Scenario: Wings configuration follows a change

- **WHEN** the panel changes the node configuration
- **THEN** the agent rewrites the Wings configuration and restarts Wings

#### Scenario: Wings configuration survives an agent restart

- **WHEN** the agent restarts
- **THEN** it renders the Wings configuration from the configuration it holds and Wings boots against it

## ADDED Requirements

### Requirement: Node agent enrolls and fetches its desired configuration

On startup the agent SHALL use its `config.yml` token to enroll a certificate when none exists, write the certificate, key, and CA to its PKI directory, serve its control endpoint over mTLS, and fetch and apply its desired configuration. The node token pair SHALL authenticate Wings, activity, and SFTP-forwarding calls to the panel.

#### Scenario: Fresh node enrolls from config.yml

- **WHEN** the agent starts with a `config.yml` from the panel and no certificate material
- **THEN** it posts a CSR with its node token, writes the returned certificate and CA, and serves its control endpoint over mTLS

#### Scenario: Agent fetches desired configuration

- **WHEN** the node enrollment succeeds
- **THEN** the agent fetches its desired configuration from the panel and applies it

#### Scenario: Wings and panel calls use the node token

- **WHEN** the agent renders Wings' configuration or reports activity to the panel
- **THEN** the node's `token_id` and `token` from `config.yml` are used

#### Scenario: Panel CA mismatch is refused

- **WHEN** the panel's enrollment response carries a CA certificate different from the one in the node's `config.yml`
- **THEN** the agent refuses the enrollment and does not serve the control endpoint
