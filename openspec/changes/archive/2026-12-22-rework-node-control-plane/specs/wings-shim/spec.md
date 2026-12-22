# Spec Delta

## ADDED Requirements

### Requirement: Node holds no client data

The node's instance records, shim, and providers SHALL carry only what an instance needs to run — provider id, kind, resources, image, network addresses, and game runtime spec — and SHALL NOT carry the owner, user accounts, passwords, SSH keys, billing data, or display labels.

#### Scenario: No user accounts on the node

- **WHEN** a server with an owner, subusers, and SFTP users exists
- **THEN** none of those accounts appear in any node-side record

#### Scenario: SFTP login answered by the panel

- **WHEN** Wings posts an SFTP login to the shim
- **THEN** the shim forwards it to the panel with the node's credential and returns the panel's answer

#### Scenario: Refusal recorded by the panel

- **WHEN** the panel refuses an SFTP login
- **THEN** the panel records the refusal as an activity event

## MODIFIED Requirements

### Requirement: Server listing and configuration

The shim SHALL list the calling node's instances with their runtime configuration, from the records the agent holds and applies through the control endpoint, paginated, and SHALL return one instance's configuration and process configuration (startup detection, stop, and resolved config files). Both the instance being transferred's old node and its new node SHALL be allowed to read its details during an active transfer.

#### Scenario: Node lists its servers

- **WHEN** a node requests the server list
- **THEN** only servers assigned to that node appear with their configuration

#### Scenario: Server details include process configuration

- **WHEN** a node requests one of its servers
- **THEN** the response contains the server settings and the resolved process configuration

#### Scenario: Old node reads during transfer

- **WHEN** the old node requests details for a server being transferred
- **THEN** the response is allowed

## REMOVED Requirements

### Requirement: SFTP authentication

**Reason**: SFTP accounts are user data and the node holds no user records. The panel's daemon-facing route authenticates SFTP logins.

**Migration**: The shim forwards Wings' SFTP authentication call to the panel's `/api/remote/sftp/auth` with the node's credential and returns the panel's answer.
