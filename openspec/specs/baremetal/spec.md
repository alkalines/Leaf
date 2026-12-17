# Baremetal Specification

## Purpose

Managing physical servers: the datacenter hierarchy, provisioning, and hardware-level operations.

## Requirements

### Requirement: Datacenter hierarchy
An administrator SHALL manage datacenters, floors, racks, and rack positions. Each baremetal server SHALL be placed in a rack position, and a position SHALL hold at most one server. A datacenter holding baremetal servers SHALL NOT be deleted. A rack SHALL declare its height and positions are unique per floor.

#### Scenario: Create datacenter hierarchy
- **WHEN** an administrator adds a datacenter, floor, and rack
- **THEN** the hierarchy appears and positions can be assigned

#### Scenario: Occupied position refused
- **WHEN** an administrator places a second server in an occupied rack position
- **THEN** the response is 409

#### Scenario: Datacenter with servers protected
- **WHEN** an administrator deletes a datacenter that holds baremetal servers
- **THEN** the response is 409

### Requirement: Baremetal servers
An administrator SHALL register baremetal servers with their rack position, hardware profile, network interfaces with primary IP and MAC address, and IPMI or Redfish management controller address. A baremetal server SHALL be assignable to a user like a server. Its status SHALL be reported from its management controller. A baremetal plan SHALL define physical hardware specs (CPU, RAM, storage).

#### Scenario: Register baremetal
- **WHEN** an administrator registers a baremetal server
- **THEN** it appears with its hardware, position, and management address

#### Scenario: Status reported
- **WHEN** a baremetal server's controller is reachable
- **THEN** its power and health status are reported

#### Scenario: Missing primary IP refused for PXE install
- **WHEN** an administrator starts an installation on a baremetal server without a primary IP
- **THEN** the response is 422 naming the missing primary IP

#### Scenario: Missing MAC refused for PXE install
- **WHEN** an administrator starts an installation on a baremetal server without a MAC address
- **THEN** the response is 422 naming the missing MAC address

### Requirement: Baremetal operations
A user with permission or an administrator SHALL power a baremetal server on, off, and reset; attach and boot an ISO; open its Java or HTML console; read its health; and generate an SSH keypair for provisioning. Operations SHALL run through the management controller and SHALL be recorded.

#### Scenario: Power on
- **WHEN** an administrator powers on a baremetal server
- **THEN** the controller executes it and the status becomes on

#### Scenario: Attach and boot ISO
- **WHEN** an administrator attaches an ISO and requests boot
- **THEN** the server boots the ISO on next power-on

#### Scenario: Java console opened
- **WHEN** an administrator opens the console
- **THEN** a console session to the controller starts

### Requirement: Baremetal provisioning and installation
An administrator SHALL start an OS installation on a baremetal server using a template or ISO and SHALL track its progress. A proxy server SHALL be configurable for baremetal networks that cannot reach the panel directly.

#### Scenario: Start installation
- **WHEN** an administrator starts an OS install on a baremetal server
- **THEN** the installation runs and its progress is reported

#### Scenario: Proxy configured
- **WHEN** an administrator configures a proxy server for a baremetal network
- **THEN** baremetal servers on that network reach the panel through it

### Requirement: Baremetal service lifecycle
A user or administrator SHALL cancel a baremetal service, which SHALL release its assignment, clear its rack position, and record the cancellation.

#### Scenario: Cancel service
- **WHEN** the owner cancels a baremetal service
- **THEN** the server is unassigned, its position is freed, and the cancellation is recorded
