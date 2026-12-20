# Spec Delta

## MODIFIED Requirements

### Requirement: Admin node screen
Administrators SHALL have a screen listing nodes with status and last-seen time and allowing registration, edits, and removal; non-admins SHALL be kept out. Node detail SHALL show overview metrics, configuration, allocations, diagnostics, bulk server actions, and a permission-gated Firewall section showing live UFW state and rules through the shared node firewall editor. The Firewall section SHALL render only with `firewall view`, and its controls only with `firewall update`.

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

#### Scenario: Node detail firewall section
- **WHEN** an administrator with `firewall view` opens a node's detail screen
- **THEN** the Firewall section shows UFW availability, enabled state, and rules, and renders rule and enable controls only with `firewall update`

#### Scenario: Node detail firewall hidden without permission
- **WHEN** an administrator lacks `firewall view` and opens a node's detail screen
- **THEN** the Firewall section does not render and no firewall request is made

### Requirement: Node administration over HTTP
Node and allocation endpoints SHALL require the matching administrative permission, including node create, list, inspect, update, delete, terminal, allocations, DHCP rebuild, media sync, stats, and node firewall list, view, and update. A user without the permission receives 403; a node-restricted user only sees and acts on nodes in their restriction and receives 404 outside it. The node collection supports filtering, sorting, deployable query, configuration document, and deployment command.

#### Scenario: Admin manages nodes
- **WHEN** an administrator creates and lists nodes
- **THEN** the node appears in the list with its fields

#### Scenario: Node deletion blocked with servers
- **WHEN** an administrator deletes a node that hosts a server
- **THEN** the response is 409 problem+json

#### Scenario: Node stats stream
- **WHEN** an administrator opens a node's stats WebSocket
- **THEN** stats messages keep arriving while it is open

#### Scenario: Deployable query
- **WHEN** an administrator queries deployable nodes for 4096 MB
- **THEN** only nodes with that capacity appear

#### Scenario: Node firewall follows permissions and restriction
- **WHEN** a caller without `firewall update` changes a node firewall or a node-restricted administrator targets a node outside the restriction
- **THEN** the first receives 403 and the second receives 404
