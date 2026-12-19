# mounts Specification

## Purpose

Shared volumes that an administrator attaches to eggs, nodes, and servers.

## Requirements

### Requirement: Mount definition
An administrator SHALL create, view, update, and delete mounts, each with a unique name, an identifier, a description, a source path, a target path, a read-only flag, and a user-mountable flag. Source and target paths SHALL reject reserved paths and target `/home/container` SHALL be rejected. A mount with no node associations SHALL apply to all nodes.

#### Scenario: Mount created
- **WHEN** an administrator creates a mount from `/srv/shared` to `/mnt/shared`
- **THEN** the mount appears in the list with its paths

#### Scenario: Reserved path rejected
- **WHEN** an administrator uses a reserved source path
- **THEN** the response is 422

#### Scenario: Duplicate name rejected
- **WHEN** an administrator creates a second mount with the same name
- **THEN** the response is 409

### Requirement: Mount associations
An administrator SHALL associate a mount with eggs, nodes, and servers, and remove those associations. Deleting a mount SHALL remove its associations. A node-restricted administrator SHALL only see and choose accessible nodes.

#### Scenario: Associate with node and egg
- **WHEN** an administrator associates a mount with one node and one egg
- **THEN** reads of the mount's nodes and eggs include both

#### Scenario: Remove association
- **WHEN** an administrator removes a node association
- **THEN** the node no longer appears for the mount and the mount remains

#### Scenario: Restricted admin scoped
- **WHEN** a node-restricted administrator lists mounts
- **THEN** only mounts associated with their nodes or with no nodes appear

### Requirement: Mounts reach servers
A server's configuration sent to its node SHALL include the mounts that apply to its egg, its node, and the server itself. A user with mount update permission SHALL attach or detach user-mountable mounts for the server.

#### Scenario: Server configuration includes mounts
- **WHEN** the node requests a server's configuration
- **THEN** the configuration lists the applicable mounts with source, target, and read-only flag

#### Scenario: Non-mountable mount refused
- **WHEN** a user tries to attach a mount that is not user-mountable
- **THEN** the response is 403
