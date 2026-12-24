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

### Requirement: Node management screen
The admin nodes screen SHALL list nodes with status and last-seen time and allow registration, edits, maintenance toggle, and removal, surfacing the API refusal when a node with servers is removed. The node detail configuration section SHALL show the node's generated `config.yml` for administrators with node update permission, offer token rotation, and hide the configuration file and token controls from callers without node update permission.

#### Scenario: Register node
- **WHEN** an administrator registers a node
- **THEN** the node appears in the list with its fields

#### Scenario: Node configuration file shown
- **WHEN** an administrator with node update permission opens a node's detail screen
- **THEN** the configuration section shows the node's `config.yml` with its uuid, token id, token, panel URL, CA certificate, control bind, and PKI directory

#### Scenario: Read-only node administrator sees no secrets
- **WHEN** a user with node view but without node update opens a node's detail screen
- **THEN** the configuration file and token rotation controls are absent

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

The admin Servers category SHALL provide a VMs screen that lists VM servers with owner, organization, node, and state and lets an administrator inspect and act on a VM. When the caller holds `server delete`, each VM row SHALL offer Remove and Force delete with confirmation before the request. Containers SHALL remain a to-be-constructed entry; Eggs SHALL list and manage game-server templates and Docker images.

#### Scenario: List all servers

- **WHEN** an administrator opens the VMs screen
- **THEN** VM servers from every owner appear

#### Scenario: Filter by owner or organization

- **WHEN** an administrator filters VMs by owner or organization
- **THEN** only matching VMs appear

#### Scenario: Containers is a placeholder

- **WHEN** an administrator opens Containers
- **THEN** a to-be-constructed empty state appears without API calls or controls

#### Scenario: Remove asks for confirmation

- **WHEN** an administrator with `server delete` chooses Remove for a VM and confirms
- **THEN** the normal delete request is sent for that VM, the dialog closes, and the VMs table refreshes

#### Scenario: Force delete reports a node error

- **WHEN** an administrator with `server delete` force-deletes a VM and the response carries a non-empty `node_error`
- **THEN** the dialog closes, the VMs table refreshes, and a warning toast names the node error

#### Scenario: Delete failure surfaces an alert

- **WHEN** a Remove or Force delete request fails
- **THEN** an error alert shows the failure

#### Scenario: Delete actions follow permission

- **WHEN** an administrator lacks `server delete`
- **THEN** Remove and Force delete are not offered in the VM row actions

#### Scenario: Deleting rows poll for completion

- **WHEN** any VM row reports the `deleting` state
- **THEN** the VMs table refreshes every two seconds until no row is deleting

### Requirement: Volume management screen
The admin volumes screen SHALL list volumes with their owner, storage pool, size, and attached server, and allow creating, resizing, detaching, and deleting volumes. The screen SHALL only appear once the volumes capability is integrated and its endpoints exist.

#### Scenario: Screen hidden before integration
- **WHEN** the volumes endpoints are not available
- **THEN** the volumes section is not offered in navigation

#### Scenario: List and detach volume
- **WHEN** the volumes capability is available and an administrator detaches a volume
- **THEN** the volume shows as detached

### Requirement: No control without a backend
The interface SHALL NOT render a control, action, or navigation entry whose backing API endpoint is unavailable, except for declared to-be-constructed navigation entries that render only an empty state, make no API calls, and expose no controls. Features whose backend arrives in another change SHALL remain hidden until integrated or appear only as a declared to-be-constructed entry.

#### Scenario: Unavailable feature hidden
- **WHEN** a capability's backend is not yet present and no placeholder is declared
- **THEN** its controls and navigation entries do not render

#### Scenario: Declared placeholder renders inert entry
- **WHEN** a capability is declared as a to-be-constructed navigation entry
- **THEN** the entry renders and its page shows only a to-be-constructed empty state without calling the API or offering controls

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

### Requirement: Administration navigation categories
The administration navigation SHALL show permission-filtered categories as collapsible buttons with nested section links. A category with no permitted sections SHALL be hidden. The categories SHALL be Infrastructure, Monitoring, Servers, Directory, Settings, and Billing, and no section SHALL render as a root link outside a category.

#### Scenario: Admin categories are collapsible buttons
- **WHEN** an administrator opens the administration navigation
- **THEN** categories are buttons that expand and collapse their nested section links, the active section's category is open, and any category can be collapsed after it is opened

#### Scenario: Related sections share a category
- **WHEN** an administrator opens the Settings category
- **THEN** Panel Settings, Backup Settings, Virtualization Settings, Container Settings, and Access Controls are listed together

#### Scenario: Servers category groups server sections
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Containers, Eggs, Operating Systems, and Backups are listed together

#### Scenario: Section gated by permission
- **WHEN** an administrator lacks permission for a section
- **THEN** that section is not offered in navigation, and a category with no permitted sections is hidden

#### Scenario: No root navigation links
- **WHEN** an administrator opens the administration navigation
- **THEN** every section appears inside a category and no Audit Logs root link is rendered

### Requirement: Infrastructure category sections
The Infrastructure category SHALL contain Network, Firewalls, Storage, Nodes, and Databases. Servers SHALL NOT appear under Infrastructure, Backups SHALL live under Servers, DNS SHALL NOT be a separate administration section, and Mounts SHALL NOT be a separate section because mounts live in Storage. Nodes SHALL open a node detail screen at `/admin/nodes/$nodeId`.

#### Scenario: Infrastructure lists low-level resources
- **WHEN** an administrator opens the Infrastructure category
- **THEN** Network, Firewalls, Storage, Nodes, and Databases appear as its sections and Backups and Mounts do not

#### Scenario: Node opens its detail screen
- **WHEN** an administrator chooses a node from the Nodes list
- **THEN** the node detail screen opens at `/admin/nodes/$nodeId`

#### Scenario: Servers are not under Infrastructure
- **WHEN** an administrator opens the Infrastructure category
- **THEN** no Servers section appears

#### Scenario: DNS is not a separate section
- **WHEN** an administrator opens the Infrastructure category
- **THEN** no DNS section appears, and DNS management is not offered in the administration interface

### Requirement: Unified Storage screen
The admin Storage screen SHALL list storage pools, storage servers, volumes, and orphaned disks as rows of one `Storages` ResourceTable with a Type column and per-type row actions, show a Mounts section below it, gate each resource kind by its permission, and manage mounts with create, association, read-only toggle, and delete actions. `/admin/mounts` SHALL redirect to `/admin/storage`.

#### Scenario: One Storages table combines storage resources
- **WHEN** an administrator with storage and volume permissions opens Storage
- **THEN** one Storages table lists the storage pools, storage servers, volumes, and orphaned disks with a Type column, and no separate Storage pools, Storage servers, Volumes, or Orphaned disks tables render

#### Scenario: Row actions follow the row type
- **WHEN** an administrator opens the row actions of a pool, a volume, or an orphaned disk
- **THEN** the pool offers Delete, the volume offers Attach or Detach, Resize, and Delete, the orphaned disk offers Remove, and the storage server offers no row actions

#### Scenario: Storage resources follow permissions
- **WHEN** an administrator holds only volume permissions and opens Storage
- **THEN** the Storages table requests only volumes, offers Add volume, and does not request pools, storage servers, or orphaned disks

#### Scenario: Mounts render below Storages
- **WHEN** an administrator with storage and mount permissions opens Storage
- **THEN** the Mounts section appears below the Storages table

#### Scenario: Mounts are managed from Storage
- **WHEN** an administrator with mount permissions chooses Create mount in Storage
- **THEN** a side sheet creates the mount and the Mounts table refreshes

#### Scenario: Mounts follow permissions
- **WHEN** an administrator holds only mount permissions and opens Storage
- **THEN** the Mounts section renders and the Storages table makes no storage requests

#### Scenario: Old Mounts path redirects
- **WHEN** an administrator opens `/admin/mounts`
- **THEN** the interface redirects to `/admin/storage`

### Requirement: Servers category sections
The Servers category SHALL contain VMs, Containers, Eggs, Operating Systems, and Backups. Containers SHALL be a to-be-constructed placeholder; Eggs SHALL replace the Docker Images placeholder with the game-server template catalog. Backups SHALL open the unified server backups and backend DB backups screen.

#### Scenario: Servers category lists server management
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Containers, Eggs, Operating Systems, and Backups appear as its sections

#### Scenario: Containers remains a placeholder
- **WHEN** an administrator opens Containers
- **THEN** a to-be-constructed empty state appears without API calls or controls

#### Scenario: Eggs manages the template catalog
- **WHEN** an administrator opens Eggs with `egg list`
- **THEN** the egg catalog renders and egg actions follow the caller's permissions

### Requirement: Directory category sections
The Directory category SHALL contain only Users and Organizations. It SHALL NOT contain admin role management, which lives under Settings.

#### Scenario: Directory lists users and organizations
- **WHEN** an administrator opens the Directory category
- **THEN** Users and Organizations appear as its sections

#### Scenario: Admin roles are not under Directory
- **WHEN** an administrator opens the Directory category
- **THEN** Access Control is not listed

### Requirement: Settings category sections
The Settings category SHALL contain Panel Settings, Authentication, Mail, Backup Settings, Virtualization Settings, Container Settings, Limits & Security, API Credentials, and Access Controls. Extensions SHALL NOT be offered until its capability is rebuilt in the `add-extensions` change. No System category SHALL be offered.

#### Scenario: Settings lists configuration sections
- **WHEN** an administrator opens the Settings category
- **THEN** Panel Settings, Authentication, Mail, Backup Settings, Virtualization Settings, Container Settings, Limits & Security, API Credentials, and Access Controls appear as its sections and Extensions does not

#### Scenario: System category is gone
- **WHEN** an administrator opens the administration navigation
- **THEN** no System category is offered

### Requirement: Backups screen
The admin Backups screen at `/admin/backups` SHALL stack Server backups and Backend DB backups as two `ResourceTable` sections without tabs. Server backups SHALL unify backup hosts, destinations, history, and orphaned backups with a Type column and per-type row actions. The screen SHALL NOT show backup plans or backup settings, and SHALL NOT request `/api/v1/backups/plans` or `/api/v1/backups/settings`.

#### Scenario: Server backups unify hosts, destinations, history, and orphaned backups
- **WHEN** an administrator opens Backups
- **THEN** one Server backups table lists backup hosts, destinations, backup history, and orphaned backups with a Type badge and per-type row actions, and no separate Destinations, Backup history, Backup hosts, or Orphaned backups tables render

#### Scenario: Orphaned backups appear once
- **WHEN** an orphaned backup also appears in the master backup history
- **THEN** the Server backups table lists it once as an Orphaned backup row with the Create server action

#### Scenario: Backup plans are removed
- **WHEN** an administrator opens Backups
- **THEN** no Backup plans table, Add plan action, or request to `/api/v1/backups/plans` appears

#### Scenario: Backend DB backups stay separate
- **WHEN** an administrator opens Backups
- **THEN** a Backend DB backups table lists panel database backups separately from the Server backups table and Record backup opens its sheet for callers with `backup create`

#### Scenario: Backup settings are not on Backups
- **WHEN** an administrator opens Backups
- **THEN** no backup settings fields render and no request to `/api/v1/backups/settings` is made

### Requirement: Backup Settings screen
The Backup Settings screen at `/admin/settings/backups` SHALL edit backup host selection, creation throttling, and in-progress prune age through the backup settings API under one Save action, gated by `backup list` with save controls requiring `backup update`.

#### Scenario: Backup Settings appears under Settings
- **WHEN** an administrator holding `backup list` opens the Settings category
- **THEN** Backup Settings is listed and opens `/admin/settings/backups`

#### Scenario: Backup settings save
- **WHEN** an administrator changes the prune age, random host selection, throttle limit, or throttle period and saves
- **THEN** `PUT /api/v1/backups/settings` persists the four fields and the saved values appear

#### Scenario: Backup settings follow permission
- **WHEN** a caller without `backup update` opens Backup Settings
- **THEN** the fields and Save button are disabled

### Requirement: Billing category sidebar mock
The Billing category SHALL list Invoices, Expenses, Products, Payment Gateways, and Custom Integrations as to-be-constructed sidebar entries. Each entry SHALL render an inert empty state until the billing capability lands.

#### Scenario: Billing lists its sections
- **WHEN** an administrator opens the Billing category
- **THEN** Invoices, Expenses, Products, Payment Gateways, and Custom Integrations appear as its sections

#### Scenario: Billing pages are inert
- **WHEN** an administrator opens a Billing section
- **THEN** a to-be-constructed empty state appears without API calls or controls

### Requirement: Audit Logs navigation
Audit Logs SHALL be a section of the Monitoring category gated by `log list`, `log view`, or `monitoring view`, and Audit Logs SHALL NOT appear as a root link outside every category.

#### Scenario: Audit Logs appears under Monitoring
- **WHEN** an administrator holds a log or monitoring permission
- **THEN** Audit Logs appears under Monitoring and opens `/admin/audit-logs`

#### Scenario: Audit Logs hidden without permission
- **WHEN** an administrator lacks `log list`, `log view`, and `monitoring view`
- **THEN** Audit Logs is not offered and Monitoring is hidden when it has no permitted sections

### Requirement: Monitoring category sections
The Monitoring category SHALL contain Monitoring, Audit Logs, Health, and Webhooks. Monitoring SHALL render a to-be-constructed empty state until the detailed monitoring capability is integrated; Webhooks SHALL render a to-be-constructed placeholder over a blurred inert table with no API calls; Audit Logs and Health SHALL remain reachable under their permissions.

#### Scenario: Monitoring placeholder
- **WHEN** an administrator opens Monitoring
- **THEN** a to-be-constructed empty state appears without API calls or controls

#### Scenario: Webhooks placeholder
- **WHEN** an administrator opens Webhooks
- **THEN** a to-be-constructed empty state appears over a blurred inert table and no webhook API requests are made

#### Scenario: Audit Logs remains reachable
- **WHEN** an administrator opens Audit Logs under Monitoring
- **THEN** the unified Audit Logs screen renders

#### Scenario: Panel operations screens are reachable
- **WHEN** an administrator holds the matching permission
- **THEN** Health and Webhooks appear under Monitoring and open their screens

### Requirement: Unified Audit Logs screen
The Audit Logs screen at `/admin/audit-logs` SHALL unify the audit ledger, the live Tasks queue, Alerts, and panel log files as stacked permission-gated sections without page-level tabs. `/admin/activity-logs`, `/admin/logs`, `/admin/activity`, and `/admin/operations` SHALL redirect to `/admin/audit-logs`.

#### Scenario: Sections stack on one screen
- **WHEN** an administrator holding `log list` and `monitoring view` opens Audit Logs
- **THEN** the Audit Logs, Tasks, Alerts, and Panel logs tables appear as stacked sections without a tab bar

#### Scenario: Sections follow permissions
- **WHEN** an administrator holds only `monitoring view`
- **THEN** the Operations section renders and the Audit Logs and Panel logs sections are not requested

#### Scenario: Old log paths redirect
- **WHEN** an administrator opens `/admin/activity-logs`, `/admin/logs`, `/admin/activity`, or `/admin/operations`
- **THEN** the interface redirects to `/admin/audit-logs`

#### Scenario: Audit log has no prune controls
- **WHEN** an administrator opens the Audit Logs section
- **THEN** the shared data grid renders with filters and entry details and no delete, prune, or edit controls

#### Scenario: Tasks shows the live queue only
- **WHEN** an administrator opens the Tasks section
- **THEN** the table requests active queued and running tasks and completed task history is read from Audit Logs

### Requirement: To-be-constructed navigation entries
Declared to-be-constructed navigation entries SHALL render only an empty state explaining that the area is under construction, SHALL NOT call an API or expose controls, and SHALL be permission-gated. An entry SHALL be removed or replaced when its capability lands.

#### Scenario: Placeholder is inert
- **WHEN** an administrator opens a to-be-constructed entry
- **THEN** only the empty state renders with no API calls and no controls

#### Scenario: Placeholder respects permissions
- **WHEN** an administrator lacks the permission for a placeholder
- **THEN** the entry is not offered in navigation

### Requirement: Operating Systems screen

The Operating Systems screen SHALL stack Local templates and ISOs as sections without page-level tabs, manage visibility-only Media Groups from a dialog, and render no separate OS Templates, Distributions, or Incus images tables. Local templates SHALL list their metadata, offer Add local template and Delete, and show distribution artwork with a generic fallback. Add local template SHALL open a wizard sheet offering Incus Image and URL sources.

#### Scenario: Templates and ISOs share the screen

- **WHEN** an administrator opens Operating Systems
- **THEN** Local templates and ISOs are reachable as stacked sections without a tab bar

#### Scenario: Media groups open in a dialog

- **WHEN** an administrator chooses to manage media groups from Operating Systems
- **THEN** a dialog opens for creating, editing, and deleting visibility-only media groups without an artwork field

#### Scenario: Artwork falls back to generic

- **WHEN** a Local template or ISO has no distribution artwork
- **THEN** the row shows the generic operating-system image

#### Scenario: Local templates table lists metadata

- **WHEN** an administrator opens Operating Systems
- **THEN** each Local template row shows distribution, release, variant, architecture, format, kind, media group, and status, with Delete as its only row action

#### Scenario: Add local template opens the source sheet

- **WHEN** an administrator chooses Add local template
- **THEN** a wizard sheet opens with Incus Image and URL choices

#### Scenario: Incus Image opens the image picker popup

- **WHEN** an administrator chooses Incus Image in the wizard
- **THEN** a shadcn Dialog popup opens with a placement node selector, search, and the available distros and images for the selected node

#### Scenario: Node selector defaults to the first online node

- **WHEN** the image picker popup loads the placement nodes and no node is selected
- **THEN** the first online node is selected, or the first node when none is online

#### Scenario: Stale node selection is cleared

- **WHEN** the selected node disappears from the placement nodes
- **THEN** the node selector clears the selection

#### Scenario: Catalog follows the selected node

- **WHEN** an administrator selects a node in the image picker popup
- **THEN** the catalog request targets that node and lists its distribution, release, variant, architecture, alias, and support values

#### Scenario: Incus image auto-fills metadata

- **WHEN** the administrator picks a catalog entry in the image picker popup
- **THEN** the popup closes and name, distribution, release, variant, architecture, kind, and format are auto-filled from the entry

#### Scenario: Selected image keeps the sheet minimal

- **WHEN** an Incus image is selected and the popup closes
- **THEN** the sheet shows only the selected image summary, name, download behavior, and media group, with metadata under an Advanced settings accordion

#### Scenario: Advanced settings exposes manual metadata

- **WHEN** the administrator expands Advanced settings
- **THEN** distribution, release, variant, architecture, format, kind, and source can be edited manually

#### Scenario: Incus images default to Pull dynamically

- **WHEN** the administrator selects an Incus image
- **THEN** the download behavior defaults to Pull dynamically

#### Scenario: URL mode downloads to all nodes

- **WHEN** the administrator chooses URL mode
- **THEN** the download behavior defaults to download to all nodes

#### Scenario: Incus template stores alias and variant

- **WHEN** the administrator submits an Incus-sourced template
- **THEN** the template is created with the Incus alias, variant, and selected download behavior, and a download task is recorded only when the download behavior is all nodes

#### Scenario: URL mode fills metadata manually

- **WHEN** the administrator chooses URL mode, enters the URL, and fills the manual metadata in the Advanced settings accordion
- **THEN** the template is created from that URL

#### Scenario: Catalog error surfaces in the sheet

- **WHEN** the node reports the OS image catalog unavailable
- **THEN** the popup or sheet shows the error instead of catalog entries and keeps the form open

#### Scenario: Placement error surfaces in the popup or sheet

- **WHEN** the placement node request fails
- **THEN** the popup or sheet shows the error and keeps the form open

#### Scenario: No separate Distributions or Incus tables

- **WHEN** an administrator opens Operating Systems
- **THEN** no separate OS Templates, Distributions, or Incus images tables render

### Requirement: Panel Settings screen
Panel Settings SHALL expose panel-level branding, appearance, display, navigation, and language settings as stacked groups under one Save button. It SHALL NOT use page-level tabs and SHALL NOT expose LDAP, operations, maintenance, update controls, or dashboard update entry.

#### Scenario: Save panel settings
- **WHEN** an administrator changes branding or display fields and saves
- **THEN** one save persists both the branding and panel settings requests and applies them across the panel

#### Scenario: Settings groups stay visible
- **WHEN** an administrator opens Panel Settings
- **THEN** branding, appearance, display and navigation, and notices are reachable without switching tabs

#### Scenario: Moved sections are gone
- **WHEN** an administrator opens Panel Settings
- **THEN** the resource search card, API credentials, login throttling, backup throttling, captcha, rate limits, allocation settings, client settings, webhook retention, LDAP authentication, operations, maintenance, updates, and dashboard update entry are absent

#### Scenario: Removed panel sections are gone
- **WHEN** an administrator opens Panel Settings
- **THEN** Hostname, Panel information, TLS certificate, Database tools, License, Cloud setup, Support access, Hooks, and Authentication providers are absent

### Requirement: Limits & Security screen
The Limits & Security screen at `/admin/settings/limits` SHALL group Container limits, Login security, Activity, Maintenance, and Notifications as separate cards. Saving SHALL persist the container limits, login security, and activity panel settings fields and the login throttling policy together; the maintenance toggle SHALL call the panel maintenance endpoint immediately. It SHALL NOT render update controls, update status, or update requests.

#### Scenario: Limits are grouped by category
- **WHEN** an administrator opens Limits & Security
- **THEN** rate limits, backup throttling, and transfer batch timeout appear in a Container limits card, captcha and login throttling appear in a Login security card, activity retention and administrator activity visibility appear in an Activity card, a Maintenance card shows the maintenance toggle, and no page-level tabs are shown

#### Scenario: Notifications is a placeholder
- **WHEN** an administrator opens Limits & Security
- **THEN** a Notifications card shows a To be constructed empty state with no webhook timeout or retention controls and no notification API requests, owned by `add-server-notifications`

#### Scenario: Saving limits updates both endpoints
- **WHEN** an administrator changes a rate limit, the login ban duration, and activity retention and saves
- **THEN** the panel settings request carries the container limit, login security, and activity fields and the login throttle request carries the attempt and ban values, with no webhook timeout or dashboard update entry field

#### Scenario: Maintenance toggles without update controls
- **WHEN** an administrator toggles Maintenance mode
- **THEN** the panel maintenance request carries the new state and no update buttons, update status, or update requests are rendered

### Requirement: Container Settings screen
The Container Settings screen at `/admin/settings/containers` SHALL configure client allocation access, allocation creation and port range, client databases, editable server descriptions, and the file edit limit in megabytes through the panel settings API. It SHALL NOT expose random database host selection.

#### Scenario: Container settings expose client and allocation options
- **WHEN** an administrator opens Container Settings
- **THEN** client allocations, allocation creation, allocation port range, client databases, editable server descriptions, and the file edit limit in MB appear, random database host is absent, and the page is not a to-be-constructed placeholder

#### Scenario: Container settings save
- **WHEN** an administrator changes allocation creation, the port range, and the file edit limit in MB and saves
- **THEN** the panel settings request carries the allocation, client, and server behavior fields with the file edit limit converted to bytes and no random database host field

### Requirement: API Credentials screen
The API Credentials screen at `/admin/settings/api-credentials` SHALL show an inert to-be-constructed placeholder over a blurred credentials table until the API access system lands in `add-api-access`. It SHALL NOT request `/api/v1/api-credentials` or `/api/v1/openapi.json`, SHALL NOT render an API endpoints table, and SHALL expose no credential create, edit, or revoke controls. The screen SHALL be gated by `api-credential list`.

#### Scenario: API credentials is a placeholder
- **WHEN** an administrator with `api-credential list` opens API Credentials
- **THEN** a to-be-constructed empty state appears over a blurred inert credentials table

#### Scenario: No endpoints table or API requests
- **WHEN** API Credentials renders
- **THEN** no API endpoints table, no credential controls, and no `/api/v1/api-credentials` or `/api/v1/openapi.json` request are made

#### Scenario: Credentials screen follows permission
- **WHEN** an administrator lacks `api-credential list`
- **THEN** API Credentials is not offered in navigation and the route redirects away

### Requirement: Authentication screen
The Authentication screen at `/admin/settings/authentication` SHALL manage panel-wide social OAuth and OIDC sign-in providers through a `ResourceTable` and a side sheet form with provider id, kind, issuer, client id, client secret, callback URL, scopes, and enabled state, and SHALL show an LDAP directory card for directory authentication. It SHALL NOT list organization-scoped SSO providers. The old `/admin/settings/social-logins` path SHALL redirect to Authentication.

#### Scenario: Authentication lists panel-wide providers
- **WHEN** an administrator opens Authentication
- **THEN** panel-wide social and OIDC providers appear, the add button opens the provider sheet, and the LDAP directory card renders

#### Scenario: LDAP directory saves
- **WHEN** an administrator saves the LDAP directory configuration on Authentication
- **THEN** the LDAP settings request persists the directory configuration

#### Scenario: Organization SSO is excluded
- **WHEN** an organization-scoped SSO provider exists
- **THEN** it does not appear on the Authentication screen

#### Scenario: Authentication actions follow permissions
- **WHEN** an administrator lacks create, update, or delete SSO permission
- **THEN** the matching add, edit, enable, disable, and remove controls are not offered

### Requirement: Admin organization SSO management
The admin Organizations inspect sheet SHALL show an Organization SSO section when the caller holds `sso list` or `sso view`, listing the organization's SSO providers, adding an organization-scoped provider through the provider form, and removing providers when the caller holds `sso delete`. A caller without SSO read permission SHALL NOT see the section.

#### Scenario: Admin manages organization SSO
- **WHEN** an administrator opens an organization's inspect sheet with SSO permissions
- **THEN** the Organization SSO section lists that organization's providers and the add form creates a provider scoped to that organization

#### Scenario: SSO section follows permissions
- **WHEN** an administrator lacks `sso list` and `sso view`
- **THEN** the Organization SSO section is not rendered

#### Scenario: SSO remove follows permission
- **WHEN** an administrator holds `sso view` but lacks `sso delete`
- **THEN** the provider rows render without a remove control

### Requirement: Mail screen
The Mail screen at `/admin/settings/mail` SHALL show SMTP configuration as a to-be-constructed placeholder over a blurred inert table with no API calls, and SHALL keep mail notification toggles and email templates configurable below it. Notification toggles SHALL save only the mail notification settings through the panel settings API.

#### Scenario: SMTP configuration is a placeholder
- **WHEN** an administrator opens Mail
- **THEN** the SMTP configuration section shows a to-be-constructed empty state over a blurred inert table and makes no SMTP request

#### Scenario: Mail notifications save
- **WHEN** an administrator changes a mail notification toggle and saves
- **THEN** the request sends only the mail notification settings and the saved values appear after reload

#### Scenario: Email templates remain configurable
- **WHEN** an administrator with email permission opens Mail
- **THEN** the Email templates table appears with its add and reset actions

### Requirement: Admin Webhooks placeholder
The admin Webhooks screen SHALL render a to-be-constructed placeholder with the card header and a blurred inert table behind an empty state, SHALL make no API calls, and SHALL expose no webhook controls. The unified global-channel screen is planned in the `add-server-notifications` change.

#### Scenario: Admin Webhooks is a placeholder
- **WHEN** an administrator opens Webhooks
- **THEN** a to-be-constructed empty state appears over a blurred table and no webhook API requests are made

### Requirement: Extension interface removed
The interface SHALL NOT load extension points, render extension admin screens, or render extension hooks. The administration shell SHALL NOT offer an Extensions section or extension-contributed links. The Extensions capability is planned in the `add-extensions` change.

#### Scenario: Interface does not load extension points
- **WHEN** a signed-in user opens any application screen
- **THEN** the interface makes no request to `/api/v1/extensions/points` and renders no extension screens or hooks

#### Scenario: Unknown extension route falls back
- **WHEN** a user visits a path that no application route declares
- **THEN** the interface shows Not found

### Requirement: Virtualization Settings screen
Virtualization Settings SHALL expose recipes, node groups, server groups, imports, baremetal, load balancers, and passthrough devices as stacked sections without page-level tabs. VPS plans, user plans, and VirtAI SHALL NOT appear.

#### Scenario: Virtualization sections stay visible
- **WHEN** an administrator opens Virtualization Settings
- **THEN** recipes, clustering groups, imports, baremetal, load balancers, and passthrough are reachable without switching tabs, and VPS plans, user plans, and VirtAI are absent

### Requirement: Access Controls roles table
Access Controls under Settings SHALL manage admin roles in one roles table that includes the permanent Root Admin role and shows each role's permission count and user count. Role assignment SHALL stay on the Users screen, and organization roles SHALL stay in organization settings.

#### Scenario: Roles table shows counts and Root Admin
- **WHEN** an administrator opens Access Controls
- **THEN** one roles table lists every role including the permanent Root Admin role, and each row shows its permission count and the number of users holding it

#### Scenario: Root Admin is permanent
- **WHEN** an administrator views the Root Admin role
- **THEN** the role cannot be edited or deleted from the table

#### Scenario: Role assignment lives on the Users screen
- **WHEN** an administrator assigns a role to an account
- **THEN** the assignment is managed from the Users screen and the Access Controls table has no assignments section

#### Scenario: Organization roles stay in organization settings
- **WHEN** a member opens organization settings
- **THEN** organization roles are managed there and not from the admin Settings category

### Requirement: Admin role editor
Creating or editing a role SHALL open a side sheet with the role name, a grouped permission list with a category toggle-all checkbox and selected count, and a node restriction selector that accepts nodes or a whole region.

#### Scenario: Role editor uses grouped permissions and node restrictions
- **WHEN** an administrator creates or edits a role
- **THEN** a side sheet opens with the role name, a nested permission list grouped by resource where each category has a toggle-all checkbox and selected count, and a node restriction selector that accepts nodes or a whole region and lets each selected node be removed

#### Scenario: Selecting a region restricts to its nodes
- **WHEN** an administrator selects a region in the node restriction selector
- **THEN** every node in that location is added to the restriction and can be removed individually

### Requirement: Network management screen

The admin Network screen SHALL manage IP groups and IPv6 subnets as stacked `ResourceTable` sections without page-level tabs. Both SHALL carry name, network CIDR, gateway, netmask derived from the CIDR, at most two DNS nameservers, associated nodes, and associated node groups; IPv6 subnets SHALL also carry a mode of individual addresses, router subnets, or both. Nodes and node groups SHALL use multi-value chip inputs instead of typed ids, and IP groups SHALL NOT carry server group associations.

#### Scenario: Network sections are visible
- **WHEN** an administrator opens Network
- **THEN** IP Groups and IPv6 subnets appear without a tab bar, and no VPCs, security groups, or DNS sections appear

#### Scenario: IP group form selects nodes and node groups with chips
- **WHEN** an administrator opens Add IP group
- **THEN** nodes and node groups are multi-value chip inputs, no server group field renders, and the request carries node and node group ids

#### Scenario: IPv6 subnet form has the same fields
- **WHEN** an administrator opens Add IPv6 subnet
- **THEN** name, CIDR, gateway, nameservers, nodes, and node groups are offered with the same chip inputs plus the subnet mode, and the IPv6 table shows netmask, mode, nameservers, nodes, and node groups

#### Scenario: Removed network features are not requested
- **WHEN** an administrator opens Network
- **THEN** the screen makes no requests to DNS, VPC, security-group, or reverse DNS endpoints

#### Scenario: Old DNS path redirects
- **WHEN** an administrator opens `/admin/dns`
- **THEN** the interface redirects to `/admin/network`

### Requirement: IP group sheet address table
The Add and Edit IP group sheet SHALL include an addresses table inside the sheet. IP range and manual IP entry SHALL add addresses to that table, each free address SHALL be removable individually, and the table SHALL show each address's state and holder. Creating a group SHALL submit its staged addresses; editing a group SHALL update its settings and manage its live addresses.

#### Scenario: IP group sheet stages range and manual addresses
- **WHEN** an administrator enters an IP range and a manual IP in Add IP group
- **THEN** the sheet addresses table lists every address, removing a row removes that address, and Create submits the remaining addresses with the group

#### Scenario: IP group sheet manages live addresses
- **WHEN** an administrator opens Edit on an IP group
- **THEN** the sheet addresses table lists each address with its state and holder, Add range and Add IP call the pool address endpoints, and only free addresses offer Remove

### Requirement: IPv6 subnet sheet

The Add and Edit IPv6 subnet sheet SHALL carry the same fields as an IP group plus a mode select with individual addresses as the default, and SHALL show the subnet's allocated addresses and router prefixes read-only. For a router or mixed subnet, the sheet SHALL offer granting a router prefix to a server.

#### Scenario: IPv6 subnet sheet shows allocated addresses
- **WHEN** an administrator opens Edit on an IPv6 subnet
- **THEN** the sheet shows the subnet's allocated addresses and router prefixes read-only

#### Scenario: IPv6 subnet sheet selects a mode
- **WHEN** an administrator creates an IPv6 subnet
- **THEN** the mode defaults to individual addresses and the request carries the selected mode

#### Scenario: IPv6 subnet sheet grants a router prefix
- **WHEN** an administrator grants a router prefix on a router or mixed subnet to a chosen server
- **THEN** the sheet calls the router-prefix endpoint and shows the new prefix after the list refreshes

### Requirement: Node firewalls placeholder
The admin Firewalls screen SHALL render a to-be-constructed empty state over a blurred inert table for node host firewall management, SHALL make no API calls, and SHALL expose no firewall-plan controls. Node firewall management is planned in the `add-node-firewall` change.

#### Scenario: Firewalls screen is a placeholder
- **WHEN** an administrator opens Firewalls
- **THEN** a to-be-constructed empty state appears over a blurred table, no firewall-plan controls or actions render, and no API requests are made

### Requirement: Monitoring placeholder screen
The admin Monitoring screen SHALL show node and fleet health, resource utilization, and alerts once the detailed monitoring capability is integrated, and SHALL show a to-be-constructed empty state with no API calls or controls until then.

#### Scenario: Monitoring placeholder before integration
- **WHEN** the detailed monitoring capability is not yet available
- **THEN** the Monitoring section shows a to-be-constructed empty state

#### Scenario: View node utilization
- **WHEN** the monitoring capability is available and an administrator opens Monitoring
- **THEN** current node utilization is shown

### Requirement: Administration list management
Administration list screens SHALL manage their resources through the shared server-driven data grid: each list SHALL query its dedicated endpoint with page, page size, and search parameters, expose its create action from the list header in a side sheet, and expose edit and delete for each row in an overflow menu with delete confirmation. Screens SHALL NOT silently show only the first server page and SHALL NOT render always-visible add forms above a list.

#### Scenario: Users list pages and searches on the server
- **WHEN** an administrator pages or searches the users list
- **THEN** the screen requests `/api/v1/users` with the page, page size, and search term and renders the returned page with its total

#### Scenario: Nodes list creates in a sheet
- **WHEN** an administrator chooses Add node
- **THEN** a side sheet opens with the node form, and saving registers the node and refreshes the list

#### Scenario: Row actions open from the overflow menu
- **WHEN** an administrator opens a row's overflow menu on a list screen
- **THEN** the permitted actions appear, with Delete last and confirmed by a dialog

#### Scenario: Paged list accepts query-string numbers
- **WHEN** an administrator opens or pages a list with `page` and `per_page` query parameters
- **THEN** the list endpoint accepts the string values and returns the requested page with its metadata

#### Scenario: Lists follow permissions
- **WHEN** an administrator lacks the permission for a list action
- **THEN** the add button and the action are not rendered

### Requirement: Parity administration screens
The administration area SHALL expose the parity screens through the shared `ResourceTable` and `FormSheet` patterns: Activity Logs, Databases, Eggs, Health, and node detail, with mounts inside Storage. Webhooks SHALL remain a to-be-constructed placeholder owned by `add-server-notifications`. Each list SHALL page and search through its own endpoint, hide controls the caller lacks permission for, and render an inert error or empty state instead of fake data.

#### Scenario: Databases add through a sheet with region and node associations
- **WHEN** an administrator adds a database
- **THEN** a side sheet opens with the host form and a Regions and nodes combobox that selects regions or individual nodes with multiple selections, and saving refreshes the list

#### Scenario: Mounts manage inside Storage
- **WHEN** an administrator opens Storage with mount permissions
- **THEN** the Mounts ResourceTable offers Create mount and row actions for associations, read-only toggle, and delete
