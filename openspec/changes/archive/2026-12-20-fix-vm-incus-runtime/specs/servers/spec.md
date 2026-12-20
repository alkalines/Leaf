# Spec Delta

## ADDED Requirements

### Requirement: Kind-specific server pages and VM guest address

A virtual machine's server sidebar and routes SHALL omit container-only Startup, Databases, and Network allocation pages, and the Server settings page SHALL omit the Wings SFTP credentials card for a virtual machine. A running VM's Console page SHALL show its guest IP address without a port, read from the node provider; it SHALL NOT show the panel allocation IP or allocation port.

#### Scenario: VM pages omit container-only entries

- **WHEN** a user opens a virtual machine
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, Server settings, and Rescue, and does not offer Startup, Databases, or Network

#### Scenario: VM route guards redirect container-only pages

- **WHEN** a user opens a VM at the Startup, Databases, or Network route
- **THEN** the server's Console opens instead

#### Scenario: Container pages remain available

- **WHEN** a user opens a container or game server
- **THEN** Startup, Databases, and Network remain available according to the caller's permissions

#### Scenario: VM Console page shows guest IP without a port

- **WHEN** the owner opens the Console page of a running VM with an Incus guest address
- **THEN** the Address field shows only the guest IP and no allocation port

#### Scenario: VM without a guest address

- **WHEN** the owner opens the Console page of a VM whose provider reports no guest address
- **THEN** the Address field shows a dash instead of the panel allocation IP
