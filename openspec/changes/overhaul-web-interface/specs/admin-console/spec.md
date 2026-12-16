# Spec Delta

## Purpose

The administration area of the panel: a permission-aware shell and management screens for nodes, users, access control, organizations, servers, volumes, networking, monitoring, and general settings.

## ADDED Requirements

### Requirement: Admin shell and navigation
The interface SHALL provide an administration area reachable only by users with administrative permissions, with navigation to each admin section the caller is permitted to use. A non-admin SHALL be kept out.

#### Scenario: Admin navigation
- **WHEN** an administrator opens the administration area
- **THEN** navigation to the permitted admin sections is shown

#### Scenario: Non-admin kept out
- **WHEN** a non-admin navigates to an admin route
- **THEN** the interface keeps them out and the API refuses admin calls

#### Scenario: Section gated by permission
- **WHEN** an administrator lacks permission for a section
- **THEN** that section is not offered in navigation

### Requirement: Node management screen
The admin nodes screen SHALL list nodes with status and last-seen time and allow registration, edits, maintenance toggle, and removal, surfacing the API refusal when a node with servers is removed.

#### Scenario: Register node
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with its fields

#### Scenario: Removal blocked surfaced
- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the interface shows the conflict error from the API

### Requirement: User management screen
The admin users screen SHALL list users with role and two-factor status and allow editing profile, assigning and removing roles, toggling the admin capability, disabling or deleting a user, and sending a password reset link. The screen SHALL refuse actions the API refuses, including deleting the last Root Admin or a user owning servers.

#### Scenario: List users
- **WHEN** an administrator opens the users screen
- **THEN** every account appears with its roles and two-factor status

#### Scenario: Assign role
- **WHEN** an administrator assigns a role to a user
- **THEN** the user's roles update in the list

#### Scenario: Protected deletion surfaced
- **WHEN** an administrator tries to delete a user who owns a server
- **THEN** the interface shows the API conflict error

### Requirement: Server management screen
The admin servers screen SHALL list every server with owner, organization, node, and state, and allow inspecting and acting on a server as an administrator.

#### Scenario: List all servers
- **WHEN** an administrator opens the servers screen
- **THEN** servers from every owner appear

#### Scenario: Filter by owner or organization
- **WHEN** an administrator filters servers by owner or organization
- **THEN** only matching servers appear

### Requirement: Volume management screen
The admin volumes screen SHALL list volumes with their owner, storage pool, size, and attached server, and allow creating, resizing, detaching, and deleting volumes. The screen SHALL only appear once the volumes capability is integrated and its endpoints exist.

#### Scenario: Screen hidden before integration
- **WHEN** the volumes endpoints are not available
- **THEN** the volumes section is not offered in navigation

#### Scenario: List and detach volume
- **WHEN** the volumes capability is available and an administrator detaches a volume
- **THEN** the volume shows as detached

### Requirement: Networking management screen
The admin networking screen SHALL manage IP pools, subnets, and related networking resources once the networking capability is integrated. The screen SHALL only appear once its endpoints exist.

#### Scenario: Screen hidden before integration
- **WHEN** the networking endpoints are not available
- **THEN** the networking section is not offered in navigation

#### Scenario: Manage IP pool
- **WHEN** the networking capability is available and an administrator adds an IP to a pool
- **THEN** the IP appears in the pool

### Requirement: Monitoring screen
The admin monitoring screen SHALL show node and fleet health, resource utilization, and alerts once the monitoring capability is integrated, and SHALL only appear once its endpoints exist.

#### Scenario: Screen hidden before integration
- **WHEN** the monitoring endpoints are not available
- **THEN** the monitoring section is not offered in navigation

#### Scenario: View node utilization
- **WHEN** the monitoring capability is available and an administrator opens monitoring
- **THEN** current node utilization is shown

### Requirement: General settings screen
The admin general settings screen SHALL expose branding, colors, theme default, mode enablement, naming, favicon, attribution, and authentication provider configuration, backed by persisted settings.

#### Scenario: Save general settings
- **WHEN** an administrator saves general settings
- **THEN** the settings persist and apply across the panel

### Requirement: No control without a backend
The interface SHALL NOT render a control, action, or navigation entry whose backing API endpoint is unavailable; features whose backend arrives in another change SHALL remain hidden until integrated.

#### Scenario: Unavailable feature hidden
- **WHEN** a capability's backend is not yet present
- **THEN** its controls and navigation entries do not render
