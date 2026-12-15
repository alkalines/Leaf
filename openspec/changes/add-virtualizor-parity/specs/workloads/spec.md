# Spec Delta

## Purpose

Alternative workload kinds beyond VMs, containers, and game servers.

## ADDED Requirements

### Requirement: Firecracker microVMs
An administrator SHALL enable microVM support on capable nodes and users SHALL create microVM servers with a kernel image, root filesystem, and resource limits. A microVM SHALL support start, stop, and status through the same lifecycle as a VM, subject to node capability.

#### Scenario: Create microVM
- **WHEN** a user creates a microVM server on a capable node
- **THEN** it is created with its kernel and rootfs and follows the normal provisioning flow

#### Scenario: Node without support refused
- **WHEN** a microVM is requested on a node without microVM support
- **THEN** the response is 422

### Requirement: VirtAI workloads
An administrator SHALL enable VirtAI on nodes with GPU capability and SHALL define the VirtAI runtime image and GPU assignment. A VirtAI workload SHALL be a server kind created with the VirtAI image, SHALL receive one or more GPUs from the node's free passthrough devices, and SHALL follow the normal lifecycle. Creation on a node without VirtAI enabled or without a free GPU SHALL be rejected.

#### Scenario: Create VirtAI workload
- **WHEN** a user creates a VirtAI server on a node with VirtAI enabled and a free GPU
- **THEN** the server is created with the VirtAI image and the GPU assigned to it

#### Scenario: No free GPU refused
- **WHEN** a VirtAI server is requested on a node with no free GPU
- **THEN** the response is 409

#### Scenario: VirtAI disabled refused
- **WHEN** a VirtAI server is requested on a node without VirtAI enabled
- **THEN** the response is 422

#### Scenario: VirtAI workload lifecycle
- **WHEN** a VirtAI server is stopped and started
- **THEN** the GPU assignment follows the server through both actions
