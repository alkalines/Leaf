# Spec Delta

## Purpose

Named sets of administrative permissions that can be assigned to users, optionally limited to specific nodes.

## ADDED Requirements

### Requirement: Permission set
A role SHALL hold permissions named `<action> <resource>`, where actions are list, view, create, update, and delete, plus resource-specific and special actions. A user SHALL hold the union of permissions from their roles.

#### Scenario: Permission granted through role
- **WHEN** a user has a role that grants node view and list
- **THEN** the user can view and list nodes

#### Scenario: Permission absent refused
- **WHEN** a user has no role granting node delete
- **THEN** deleting a node returns 403

#### Scenario: Resource vocabulary covers every managed resource
- **WHEN** the permission list is enumerated
- **THEN** it includes list and view permissions for servers, nodes, allocations, users, eggs, database hosts, databases, mounts, roles, webhooks, backup hosts, and application tokens, plus the special settings, health, activity, log, and plugin permissions

#### Scenario: Special actions enumerated
- **WHEN** the permission list is enumerated
- **THEN** it includes egg import and export, settings view and update, health view, activity view and IP view, log view and delete, and extension view, create, update, and delete

### Requirement: Root admin
The installation SHALL have a built-in Root Admin role. A Root Admin SHALL pass every permission check, SHALL NOT be assigned through the application API, SHALL NOT hold other roles, and the last Root Admin SHALL NOT be deleted or demoted. A non-root administrator SHALL NOT modify or delete a Root Admin.

#### Scenario: Root admin bypasses checks
- **WHEN** a Root Admin calls any admin endpoint
- **THEN** the request succeeds regardless of other roles

#### Scenario: Root admin assignment refused over API
- **WHEN** the application API tries to assign the Root Admin role
- **THEN** the response is 403

#### Scenario: Last root admin protected
- **WHEN** an administrator tries to delete the only Root Admin
- **THEN** the request is refused and the account remains

### Requirement: Node-restricted roles
A role SHALL optionally be restricted to a set of nodes. A user holding only node-restricted roles SHALL see and act on only the servers, allocations, and nodes in that set, and SHALL NOT use panel-session application API calls. Root Admin ignores the restriction.

#### Scenario: Restricted user sees only their nodes
- **WHEN** a user restricted to one node lists nodes
- **THEN** only that node appears

#### Scenario: Restricted user cannot target another node
- **WHEN** a user restricted to one node tries to update another node
- **THEN** the response is 404

#### Scenario: Restriction survives node removal
- **WHEN** the node a restricted role referenced is deleted
- **THEN** the role remains restricted and grants no access to other nodes

### Requirement: Role management
Administrators with role permissions SHALL list, view, create, update, and delete roles. A role assigned to any user SHALL NOT be deleted, and the Root Admin role SHALL NOT be deleted or renamed.

#### Scenario: Role assigned blocks deletion
- **WHEN** an administrator deletes a role that users still hold
- **THEN** the request fails with 409

#### Scenario: Root admin role protected
- **WHEN** an administrator deletes the Root Admin role
- **THEN** the request is refused
