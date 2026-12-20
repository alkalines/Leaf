# Admin Console Specification

## Purpose

The administration area of the panel: a permission-aware shell and management screens for nodes, users, access control, organizations, servers, volumes, networking, monitoring, and general settings.

## Requirements

### Requirement: Admin shell and navigation
The interface SHALL provide an administration area reachable only by users with administrative permissions. Administration routes SHALL render a dedicated shell that replaces the normal sidebar and organization switcher. The brand link SHALL open the administration overview, the sidebar SHALL contain the link back to the normal dashboard, and the navigation SHALL NOT list an Overview entry. A non-admin SHALL be kept out.

#### Scenario: Admin navigation
- **WHEN** an administrator opens the administration area
- **THEN** the dedicated administration shell lists the permitted categories and sections, with no Overview entry

#### Scenario: Normal shell replaced
- **WHEN** an administrator opens an admin screen
- **THEN** the normal sidebar and organization switcher are not rendered and Back to dashboard is in the sidebar

#### Scenario: Brand opens the administration overview
- **WHEN** an administrator clicks the brand name or logo in the administration sidebar
- **THEN** the administration overview opens

#### Scenario: Administration overview metrics
- **WHEN** an administrator opens the administration overview
- **THEN** operational metrics for servers, errors, nodes, alerts, and notifications appear instead of category links

#### Scenario: Non-admin kept out
- **WHEN** a non-admin navigates to an admin route
- **THEN** the interface keeps them out and the API refuses admin calls

### Requirement: Admin navigation categories
The administration navigation SHALL show permission-filtered categories as collapsible buttons with nested section links. General Settings, Platform, Clustering, and Panel SHALL share the System category. Media SHALL be its own category containing OS Templates, ISOs, and Media Groups. A category with no permitted sections SHALL be hidden.

#### Scenario: Admin categories are collapsible buttons
- **WHEN** an administrator opens the administration navigation
- **THEN** categories are buttons that expand and collapse their nested section links, and the active section's category is open

#### Scenario: Related sections share a category
- **WHEN** an administrator opens the System category
- **THEN** General Settings, Platform, Clustering, and Panel are listed together

#### Scenario: Media has its own category
- **WHEN** an administrator opens the Media category
- **THEN** OS Templates, ISOs, and Media Groups are listed as separate sections

#### Scenario: Section gated by permission
- **WHEN** an administrator lacks permission for a section
- **THEN** that section is not offered in navigation, and a category with no permitted sections is hidden

### Requirement: Node management screen
The admin nodes screen SHALL list nodes with status and last-seen time and allow registration, edits, maintenance toggle, and removal, surfacing the API refusal when a node with servers is removed.

#### Scenario: Register node
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with its fields

#### Scenario: Removal blocked surfaced
- **WHEN** an administrator removes a node that still hosts a server
- **THEN** the interface shows the conflict error from the API

### Requirement: User management screen
The admin users screen SHALL present accounts in the reusable card-framed data grid with role and two-factor status. Each row SHALL end with an actions menu offering Edit, Reset password, and Delete. Editing SHALL open a dialog managing the profile, roles, administrator capability, and externally-managed state; deleting SHALL ask for confirmation. The screen SHALL refuse actions the API refuses, including deleting the last Root Admin or a user owning servers.

#### Scenario: List users
- **WHEN** an administrator opens the users screen
- **THEN** every account appears in the data grid with its roles and two-factor status

#### Scenario: Row actions menu
- **WHEN** an administrator opens a row's actions menu
- **THEN** Edit, Reset password, and Delete are offered

#### Scenario: Edit dialog manages roles and access
- **WHEN** an administrator edits a user, changes the profile, toggles the administrator capability, and assigns a role
- **THEN** the account update and role assignment are sent to the API

#### Scenario: Delete asks for confirmation
- **WHEN** an administrator chooses Delete from a row's actions menu and confirms
- **THEN** the delete request is sent and the account is removed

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
The admin general settings screen SHALL expose branding, colors, theme default, mode enablement, naming, favicon, attribution, authentication provider configuration, LDAP, login throttling, and support access as stacked settings groups, backed by persisted settings. It SHALL NOT use page-level tabs.

#### Scenario: Save general settings
- **WHEN** an administrator saves general settings
- **THEN** the settings persist and apply across the panel

#### Scenario: Settings groups stay visible
- **WHEN** an administrator opens General Settings
- **THEN** branding, appearance, authentication providers, LDAP, login throttling, and support access are reachable without switching tabs

### Requirement: No control without a backend
The interface SHALL NOT render a control, action, or navigation entry whose backing API endpoint is unavailable; features whose backend arrives in another change SHALL remain hidden until integrated.

#### Scenario: Unavailable feature hidden
- **WHEN** a capability's backend is not yet present
- **THEN** its controls and navigation entries do not render

### Requirement: Audit Logs screen
The administration area SHALL provide a permission-gated Audit Logs screen at `/admin/audit-logs` under Monitoring that stacks the audit ledger, the live Tasks queue, Alerts, and Panel logs as sections without page-level tabs. Legacy `/admin/activity-logs`, `/admin/activity`, `/admin/operations`, and `/admin/logs` routes SHALL redirect to `/admin/audit-logs`. The screen SHALL NOT render a separate Activity section or any delete, prune, or edit control for audit entries.

#### Scenario: Administrator opens Audit Logs
- **WHEN** an administrator holding `log list` opens `/admin/audit-logs`
- **THEN** the audit ledger, live Tasks queue, Alerts, and Panel logs sections appear according to permissions

#### Scenario: Legacy activity route redirects
- **WHEN** an administrator opens `/admin/activity-logs` or `/admin/activity`
- **THEN** the interface redirects to `/admin/audit-logs`

#### Scenario: Audit section hidden without permission
- **WHEN** an administrator lacks `log list`
- **THEN** the Audit Logs section and navigation entry are not offered and the audit endpoint is not requested

#### Scenario: Live Tasks queue only
- **WHEN** an administrator opens the Tasks section
- **THEN** only queued and running tasks are requested and completed task history is absent
