# Spec Delta

## MODIFIED Requirements

### Requirement: Lifecycle and console calls
The service SHALL expose: instance delete, power action, and instance status as request-response calls, and a bidirectional console stream where input flows to the instance and output flows back. Instance specs carry kind, cpu, memory, disk, image, and provider extras. Power actions SHALL include a forced stop distinct from a graceful stop. Console streams SHALL support VNC sessions for VMs in addition to the text console.

#### Scenario: Console is bidirectional
- **WHEN** the panel sends console input on an open console stream
- **THEN** output produced by the instance in response arrives on the same stream

#### Scenario: Forced stop over the protocol
- **WHEN** the panel requests a forced stop
- **THEN** the provider stops the instance without a graceful shutdown

#### Scenario: VNC session proxied
- **WHEN** the panel opens a VNC console stream for a VM
- **THEN** the VNC session's bytes flow through the stream to the browser client

## ADDED Requirements

### Requirement: Media and storage operations over the protocol
The protocol SHALL expose template and ISO operations (list, download with progress, delete), storage operations (list pools with capacity, create and delete volumes, resize disks, list orphaned disks, SMART and RAID health), and passthrough device listing. Each operation SHALL report errors with the node's reason.

#### Scenario: Template download over protocol
- **WHEN** the panel requests a template download on a node
- **THEN** progress events stream back and completion is reported

#### Scenario: Pool capacity reported
- **WHEN** the panel lists a node's storage pools
- **THEN** each pool reports its capacity and usage

### Requirement: Server operations over the protocol
The protocol SHALL expose rebuild, clone (with optional snapshot), resize (live and offline), migrate (live and offline, including disk-only), rescue enable and disable, hostname and root password change, and bandwidth and speed cap application. Unsupported operations SHALL return an explicit unsupported status.

#### Scenario: Clone over the protocol
- **WHEN** the panel requests a clone with disks
- **THEN** the node copies the disks and reports progress and the new provider id

#### Scenario: Unsupported live migrate reported
- **WHEN** live migration is requested on a node without it
- **THEN** the call fails with an unsupported error naming the operation

### Requirement: Network operations over the protocol
The protocol SHALL expose firewall rule application and removal, VPC subnet and tunnel configuration, IP allocation hooks for DHCP rebuild, and bandwidth metering reports for instances and nodes.

#### Scenario: Firewall rules applied
- **WHEN** the panel sends firewall rules for a server
- **THEN** the node applies them and reports success

#### Scenario: Bandwidth metering reported
- **WHEN** the panel requests a node's bandwidth metering
- **THEN** per-instance usage counters are returned
