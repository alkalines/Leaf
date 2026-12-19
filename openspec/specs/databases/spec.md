# databases Specification

## Purpose

Provisioning and managing a server's databases on administrator-defined database hosts.

## Requirements

### Requirement: Database hosts
An administrator SHALL manage database hosts with a name, hostname, port, administrator credentials, maximum database count, and associated nodes. Credentials SHALL be stored encrypted and never returned by read endpoints. A host SHALL report full when its database count reaches its maximum. A node-restricted administrator SHALL only see and choose accessible nodes.

#### Scenario: Host created
- **WHEN** an administrator creates a host with port 3306 and a limit of 10
- **THEN** the host appears without its password and reports not full

#### Scenario: Host full
- **WHEN** the host's database count reaches its limit
- **THEN** it reports full and new databases on it are refused

#### Scenario: Restricted admin scoped
- **WHEN** a node-restricted administrator lists or edits database hosts
- **THEN** only hosts associated with their nodes or with no nodes are offered

### Requirement: Server databases
A user with database create permission SHALL create a database on a host linked to the server's node with a name, remote access pattern, and optional connection limit. The panel prefixes name and username with the server identifier, generates a password, and provisions database, user, and grant within server and host limits. With random host selection enabled it chooses a linked or global host and generates a missing name; a global host requires random selection.

#### Scenario: Database created
- **WHEN** the owner creates a database named `app` on a linked host
- **THEN** a database and user exist on the host with the server prefix and the response includes the generated password

#### Scenario: Invalid name rejected
- **WHEN** the owner submits a name with characters outside the allowed set
- **THEN** the response is 422 and nothing is created on the host

#### Scenario: Names validated and quoted
- **WHEN** a name contains characters needing quoting
- **THEN** the statement runs with the identifier quoted safely

#### Scenario: Server limit reached
- **WHEN** the server already holds databases equal to its limit
- **THEN** the response is 409

#### Scenario: No linked host
- **WHEN** the server's node has no associated host
- **THEN** the request fails with 409

#### Scenario: Global host only with random selection
- **WHEN** random host selection is disabled and the server's node has no associated host
- **THEN** creating a database fails with 409

#### Scenario: Connection limit applied
- **WHEN** the owner sets a maximum connection count of 50
- **THEN** the created user is limited to 50 connections

#### Scenario: Random host and name chosen
- **WHEN** random host selection is enabled and the owner omits the host and name
- **THEN** an available linked or global host is chosen and a name is generated

#### Scenario: Client databases disabled
- **WHEN** the client database feature is disabled
- **THEN** creating a database returns 403

### Requirement: Listing, password rotation, and deletion
A user with database read permission SHALL list databases, seeing passwords only with database view password permission. A user with database update permission SHALL rotate a database's password, returning the new one, and a failed rotation SHALL leave the existing account usable. A user with database delete permission SHALL delete the database and its user.

#### Scenario: Password hidden without permission
- **WHEN** a subuser without view password lists databases
- **THEN** passwords are omitted

#### Scenario: Rotate password
- **WHEN** the owner rotates a database password
- **THEN** the old password stops working and the new one works

#### Scenario: Delete removes remote objects
- **WHEN** the owner deletes a database
- **THEN** the database and user no longer exist on the host

### Requirement: Database operations are logged
Creating, rotating a password, and deleting a database SHALL record activity events on the server.

#### Scenario: Create logged
- **WHEN** the owner creates a database
- **THEN** a database create activity record exists
