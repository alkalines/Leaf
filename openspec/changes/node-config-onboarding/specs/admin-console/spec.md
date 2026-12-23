# Spec Delta

## MODIFIED Requirements

### Requirement: Node management screen

The admin nodes screen SHALL list nodes with status and last-seen time and allow registration, edits, maintenance toggle, and removal, surfacing the API refusal when a node with servers is removed. The node detail configuration section SHALL show the node's generated `config.yml` for administrators with node update permission, offer token rotation, and hide the configuration file and token controls from callers without node update permission.

#### Scenario: Register node

- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with its fields

#### Scenario: Node configuration file shown

- **WHEN** an administrator with node update permission opens a node's detail screen
- **THEN** the configuration section shows the node's `config.yml` with its uuid, token id, token, panel URL, CA certificate, control bind, and PKI directory

#### Scenario: Read-only node administrator sees no secrets

- **WHEN** a user with node view but without node update opens a node's detail screen
- **THEN** the configuration file and token rotation controls are absent

#### Scenario: Removal blocked surfaced

- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the interface shows the conflict error from the API
