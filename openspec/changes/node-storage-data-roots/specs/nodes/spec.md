## MODIFIED Requirements

### Requirement: Node connection and service fields

A node SHALL carry an address, a scheme of HTTP or HTTPS, a behind-proxy flag, daemon listen, connect, and SFTP ports, an SFTP alias, a base directory, an upload size limit, a public flag, a description, tags, and a storage path. The storage path SHALL be an absolute host directory, defaulting to `/var/lib/leaf`, and SHALL NOT be `/` or a system directory. A loopback address SHALL be rejected. A behind-proxy node SHALL use its connect port as its listen port.

#### Scenario: Node fields stored

- **WHEN** an administrator registers a node with a hostname, scheme, and SFTP port
- **THEN** the node reports those fields

#### Scenario: Loopback rejected

- **WHEN** an administrator registers a node with address `localhost`
- **THEN** the response is 422

#### Scenario: Behind proxy

- **WHEN** a node is marked behind a proxy
- **THEN** its listen port equals its connect port

#### Scenario: Node tags and public flag stored

- **WHEN** an administrator marks a node public and assigns tags
- **THEN** the node reports the public flag and its tags

#### Scenario: Storage path stored

- **WHEN** an administrator sets a node's storage path to `/srv/leaf`
- **THEN** the node reports `/srv/leaf` as its storage path

#### Scenario: Relative or system storage path rejected

- **WHEN** an administrator sets a node's storage path to a relative path, `/`, or a system directory such as `/etc`
- **THEN** the response is 422 and the node keeps its previous storage path

### Requirement: Admin node screen

Administrators SHALL have a screen listing nodes with their status and last-seen time, and allowing registration, edits, and removal. The screen is not reachable by non-admins. The node detail screen SHALL show overview metrics, configuration, allocations, diagnostics, bulk server actions, the storage path, and each data root with its purpose and observed health. The node edit sheet SHALL edit the storage path.

#### Scenario: Admin sees node status

- **WHEN** an administrator opens the nodes screen
- **THEN** each node appears with its status and last-seen time

#### Scenario: Non-admin has no access

- **WHEN** a non-admin navigates to the admin nodes route
- **THEN** the interface keeps them out of it

#### Scenario: Node detail metrics

- **WHEN** an administrator opens a node's detail screen
- **THEN** capacity, allocations, and live utilization appear

#### Scenario: Node detail follows the caller's permissions

- **WHEN** an administrator with node view but without node update opens a node's detail screen
- **THEN** the configuration credentials are redacted and the controls that change the node, its allocations, or its servers are absent

#### Scenario: Node detail shows the storage path and data roots

- **WHEN** an administrator opens a node's detail screen
- **THEN** the storage path and every data root with its purpose and observed health appear

## ADDED Requirements

### Requirement: Node storage path in the desired configuration

The panel SHALL include the node's storage path and the data roots derived from it in the node's desired configuration, and a storage path change SHALL save and push a new revision.

#### Scenario: Storage path change pushes derived roots

- **WHEN** an administrator changes a node's storage path
- **THEN** the panel saves a desired revision whose data roots sit under the new path and pushes it to the node
