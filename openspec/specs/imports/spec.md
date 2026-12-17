# Imports Specification

## Purpose

Bringing existing instances from other panels and platforms into Leaf.

## Requirements

### Requirement: Import from other panels
An administrator SHALL import servers from SolusVM, Proxmox, OpenVZ 6 and 7, Xen, XenServer/XCP-ng, KVM, and VMware by supplying the source's connection parameters. The import SHALL discover the source's instances, let the administrator select which to import, and create matching Leaf servers with their existing disks preserved. Import SHALL run as a task per instance and SHALL report per-instance outcomes.

#### Scenario: Discover instances
- **WHEN** an administrator connects an import source
- **THEN** its instances are listed with their resources and node placement

#### Scenario: Import an instance
- **WHEN** an administrator imports a selected instance
- **THEN** a Leaf server is created referencing the existing disk and it reports running

#### Scenario: Import failure reported
- **WHEN** an instance cannot be imported
- **THEN** the task fails with the reason and other instances continue

#### Scenario: Source unreachable reported
- **WHEN** the administrator supplies an unreachable or invalid source
- **THEN** the discovery fails with the connection error and no server is created

### Requirement: Import VPS backups
An administrator SHALL import backup archives produced by a supported source into the backup library so they can be restored into Leaf servers.

#### Scenario: Backup imported
- **WHEN** an administrator imports a backup archive
- **THEN** it appears in the backup history and is restorable

### Requirement: Imported server parity
An imported server SHALL support the same lifecycle operations as a server created in Leaf once the import completes. The import SHALL record the source platform and original identifier on the server.

#### Scenario: Imported server lifecycle
- **WHEN** an imported server is stopped and started
- **THEN** both actions work as for a native server

#### Scenario: Source recorded
- **WHEN** an import completes
- **THEN** the server record names the source platform and its original id
