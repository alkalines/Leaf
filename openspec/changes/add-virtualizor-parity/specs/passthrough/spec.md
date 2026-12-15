# Spec Delta

## Purpose

Passing host devices, especially GPUs and USB devices, through to virtual machines.

## ADDED Requirements

### Requirement: Passthrough device catalog
An administrator SHALL list the passthrough-capable devices a node reports, with their vendor and product identifiers, type, and current assignment, and SHALL register devices for passthrough.

#### Scenario: Devices listed
- **WHEN** an administrator opens a node's passthrough devices
- **THEN** its GPUs and USB devices appear with identifiers and assignment

### Requirement: Attach and detach devices
An administrator SHALL attach a registered device to a VM and detach it. A device attached to one VM SHALL NOT be attachable to another. Attachment SHALL require the VM to be stopped unless the node supports hot-plug.

#### Scenario: Attach GPU
- **WHEN** an administrator attaches a free GPU to a stopped VM
- **THEN** the VM reports the GPU and the device is marked assigned

#### Scenario: Device in use refused
- **WHEN** an administrator attaches a device already attached to another VM
- **THEN** the response is 409

#### Scenario: Hot-plug unsupported
- **WHEN** an administrator attaches a device to a running VM on a node without hot-plug
- **THEN** the response is 409

### Requirement: GPU specifics
For GPU passthrough the panel SHALL support marking a device as a VGA controller, dumping the GPU BIOS for the VM where needed, and blacklisting GPU modules on the host.

#### Scenario: VGA controller marked
- **WHEN** an administrator registers a GPU as a VGA controller
- **THEN** attaching it exposes it as the VM's primary display device
