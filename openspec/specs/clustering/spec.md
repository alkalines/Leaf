# Clustering Specification

## Purpose

Operating several nodes as one managed fleet, including grouping, failover, and node-level access.

## Requirements

### Requirement: Master and slave nodes
The panel SHALL support a master node that coordinates slave nodes. A slave SHALL register with the master using its address, key, and password, report its identity and capacity, and synchronize server and configuration state. A slave SHALL reject panel-local operations that must run on the master. A node whose version differs from the master SHALL refuse migration and cloning until updated.

#### Scenario: Slave registers with master
- **WHEN** a slave node is configured with the master's address
- **THEN** the master lists the slave with its status and capacity

#### Scenario: Slave rejects master-only operation
- **WHEN** a master-only operation is attempted on a slave
- **THEN** the response is 409

#### Scenario: Version mismatch refused
- **WHEN** a source or destination node runs a different version than the master
- **THEN** migration and cloning are refused with the version error

### Requirement: Hypervisor groups and regions
An administrator SHALL create node groups (regions) with a name and member nodes, and SHALL assign server groups for placement. A server SHALL be placed only on nodes in its allowed group. A node group SHALL carry whether it supports high availability.

#### Scenario: Create node group
- **WHEN** an administrator creates a region with two nodes
- **THEN** the region appears with both members

#### Scenario: Placement respects group
- **WHEN** a server is created for a group
- **THEN** only nodes in that group are considered

### Requirement: High availability
An administrator SHALL enable high availability for a server so that the panel restarts it on another node in the group when its node fails. The panel SHALL record failover events and SHALL restore the original placement when the failed node returns. Enabling HA SHALL require shared storage and SHALL refuse a server whose node lacks it.

#### Scenario: Failover on node failure
- **WHEN** a node hosting an HA server goes offline
- **THEN** the server is restarted on another node in the group and the failover is recorded

#### Scenario: HA requires shared storage
- **WHEN** an administrator enables HA on a server whose node lacks shared storage
- **THEN** the request is rejected with 422

### Requirement: Node sync and DHCP rebuild
An administrator SHALL synchronize a node's templates, ISOs, and configuration with the master, and SHALL rebuild a node's DHCP configuration. Sync SHALL report per-item results.

#### Scenario: Node sync
- **WHEN** an administrator synchronizes a node
- **THEN** missing templates and ISOs are downloaded and results are reported

#### Scenario: DHCP rebuilt
- **WHEN** an administrator rebuilds a node's DHCP
- **THEN** the node's DHCP configuration is regenerated from its allocations

### Requirement: Node SSH keys and terminal
An administrator SHALL store SSH keys per node and open an interactive terminal to a node from the panel. Terminal sessions SHALL be recorded in the admin log with actor and duration.

#### Scenario: Open node terminal
- **WHEN** an administrator opens a node terminal
- **THEN** a shell session opens and the session is logged

#### Scenario: SSH key added
- **WHEN** an administrator adds an SSH key to a node
- **THEN** the key is stored for the node and never returned in reads
