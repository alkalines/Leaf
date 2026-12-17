# Access Control Specification

## Purpose

Roles and permissions that authorize panel actions, replacing the single administrator flag wherever a fine-grained permission exists.

## Requirements

### Requirement: Permission vocabulary
A permission SHALL be named `<action> <resource>`, where actions include list, view, create, update, and delete plus resource-specific actions. The vocabulary SHALL cover every managed resource and SHALL be enumerable from the API.

#### Scenario: Permission granted through role
- **WHEN** a user holds a role granting node view and list
- **THEN** the user can view and list nodes

#### Scenario: Permission absent refused
- **WHEN** a user has no role granting node delete
- **THEN** deleting a node returns 403

#### Scenario: Vocabulary enumerable
- **WHEN** the permission catalog is fetched
- **THEN** it lists permissions for every managed resource

### Requirement: Roles
A role SHALL hold a set of permissions and SHALL be assignable to users. A user SHALL hold the union of permissions from their roles. A role assigned to a user SHALL NOT be deleted, and the built-in Root Admin role SHALL NOT be deleted or renamed.

#### Scenario: Assign role
- **WHEN** an administrator assigns a role to a user
- **THEN** the user gains its permissions immediately

#### Scenario: Assigned role deletion refused
- **WHEN** an administrator deletes a role still assigned to a user
- **THEN** the response is 409

#### Scenario: Root Admin role protected
- **WHEN** an administrator tries to delete or rename Root Admin
- **THEN** the request is refused

### Requirement: Root Admin
The installation SHALL have a built-in Root Admin role that passes every permission check. The first registered account SHALL receive Root Admin. Root Admin SHALL NOT be assigned through the application API, and the last Root Admin SHALL NOT be deleted or demoted. A non-root administrator SHALL NOT modify or delete a Root Admin.

#### Scenario: Root admin bypasses checks
- **WHEN** a Root Admin calls any admin endpoint
- **THEN** the request succeeds

#### Scenario: Last root admin protected
- **WHEN** an administrator tries to delete the only Root Admin
- **THEN** the request is refused and the account remains

#### Scenario: Root assignment through API refused
- **WHEN** the application API tries to assign the Root Admin role
- **THEN** the response is 403

### Requirement: Node-restricted roles
A role SHALL optionally restrict its permissions to a set of nodes. A user holding only node-restricted roles SHALL see and act on only the servers, allocations, and nodes in that set. Removing a node SHALL leave the restriction intact without granting access elsewhere.

#### Scenario: Restricted user sees only their nodes
- **WHEN** a user restricted to one node lists nodes
- **THEN** only that node appears

#### Scenario: Restricted user cannot target another node
- **WHEN** a user restricted to one node tries to update another node
- **THEN** the response is 404

### Requirement: Authorization enforcement
Every administrative endpoint SHALL authorize the caller against the required permission, refusing with 403 when absent. Endpoints SHALL derive the caller from the verified session or token and SHALL NOT trust a client-supplied identity.

#### Scenario: Limited admin refused
- **WHEN** an administrator without the server create permission creates a server
- **THEN** the response is 403

#### Scenario: Client-supplied identity ignored
- **WHEN** a request carries a user id that differs from the authenticated session
- **THEN** the request acts as the authenticated session's user, not the supplied id

### Requirement: Permission-aware interface
The interface SHALL hide or disable controls the caller lacks permission for, based on the caller's permissions from the API, and SHALL still surface server-side refusals as errors.

#### Scenario: Ungranted section hidden
- **WHEN** an administrator without node permission opens the admin area
- **THEN** the nodes section is not offered

#### Scenario: Server refusal surfaced
- **WHEN** an action the interface offered is refused by the API
- **THEN** the interface shows the API error instead of pretending success

### Requirement: Access control admin view
The interface SHALL provide an access-control admin page to list, create, edit, and delete roles with their permissions and node restrictions, and to assign roles to users.

#### Scenario: Create role
- **WHEN** an administrator creates a role granting server and monitoring permissions
- **THEN** the role appears and can be assigned to users

#### Scenario: Assign role from users page
- **WHEN** an administrator assigns a role to a user from the users page
- **THEN** the user's roles reflect the assignment
