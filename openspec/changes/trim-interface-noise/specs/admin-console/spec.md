## MODIFIED Requirements

### Requirement: Server management screen
The admin Servers category SHALL provide a VMs screen that lists VM servers with owner, organization, node, and state and allows inspecting and acting on a VM as an administrator. Containers SHALL stay out of navigation until its management screen is built, and its route SHALL render a to-be-constructed empty state; Eggs SHALL list and manage game-server templates and Docker images.

#### Scenario: List all servers
- **WHEN** an administrator opens the VMs screen
- **THEN** VM servers from every owner appear

#### Scenario: Filter by owner or organization
- **WHEN** an administrator filters VMs by owner or organization
- **THEN** only matching VMs appear

#### Scenario: Containers is a placeholder
- **WHEN** an administrator opens the Containers route directly
- **THEN** a to-be-constructed empty state appears without API calls or controls

### Requirement: No control without a backend
The interface SHALL NOT render a control, action, or navigation entry whose backing API endpoint is unavailable. Features whose backend arrives in another change SHALL remain out of navigation until integrated; a route reserved for such a feature SHALL render only an empty state, make no API calls, and expose no controls.

#### Scenario: Unavailable feature hidden
- **WHEN** a capability's backend is not yet present
- **THEN** its controls and navigation entries do not render

#### Scenario: Declared placeholder renders inert entry
- **WHEN** an administrator opens the reserved route of a capability that is not built
- **THEN** navigation offers no entry for it and the page shows only a to-be-constructed empty state without calling the API or offering controls

### Requirement: Administration navigation categories
The administration navigation SHALL show permission-filtered categories as collapsible buttons with nested section links. A category with no permitted sections SHALL be hidden. The categories SHALL be Infrastructure, Monitoring, Servers, Directory, and Settings, and no section SHALL render as a root link outside a category.

#### Scenario: Admin categories are collapsible buttons
- **WHEN** an administrator opens the administration navigation
- **THEN** categories are buttons that expand and collapse their nested section links, the active section's category is open, and any category can be collapsed after it is opened

#### Scenario: Related sections share a category
- **WHEN** an administrator opens the Settings category
- **THEN** Panel Settings, Backup Settings, Virtualization Settings, Container Settings, and Access Controls are listed together

#### Scenario: Servers category groups server sections
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Eggs, Operating Systems, and Backups are listed together

#### Scenario: Section gated by permission
- **WHEN** an administrator lacks permission for a section
- **THEN** that section is not offered in navigation, and a category with no permitted sections is hidden

#### Scenario: No root navigation links
- **WHEN** an administrator opens the administration navigation
- **THEN** every section appears inside a category and no Audit Logs root link is rendered

### Requirement: Infrastructure category sections
The Infrastructure category SHALL contain Network, Storage, Nodes, and Databases. Firewalls SHALL join it when node firewall management is built. Servers SHALL NOT appear under Infrastructure, Backups SHALL live under Servers, DNS SHALL NOT be a separate administration section, and Mounts SHALL NOT be a separate section because mounts live in Storage. Nodes SHALL open a node detail screen at `/admin/nodes/$nodeId`.

#### Scenario: Infrastructure lists low-level resources
- **WHEN** an administrator opens the Infrastructure category
- **THEN** Network, Storage, Nodes, and Databases appear as its sections and Firewalls, Backups, and Mounts do not

#### Scenario: Node opens its detail screen
- **WHEN** an administrator chooses a node from the Nodes list
- **THEN** the node detail screen opens at `/admin/nodes/$nodeId`

#### Scenario: Servers are not under Infrastructure
- **WHEN** an administrator opens the Infrastructure category
- **THEN** no Servers section appears

#### Scenario: DNS is not a separate section
- **WHEN** an administrator opens the Infrastructure category
- **THEN** no DNS section appears, and DNS management is not offered in the administration interface

### Requirement: Servers category sections
The Servers category SHALL contain VMs, Eggs, Operating Systems, and Backups. Containers SHALL join it when container management is built; Eggs SHALL replace the Docker Images placeholder with the game-server template catalog. Backups SHALL open the unified server backups and backend DB backups screen.

#### Scenario: Servers category lists server management
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Eggs, Operating Systems, and Backups appear as its sections and Containers does not

#### Scenario: Containers remains a placeholder
- **WHEN** an administrator opens the Containers route directly
- **THEN** a to-be-constructed empty state appears without API calls or controls

#### Scenario: Eggs manages the template catalog
- **WHEN** an administrator opens Eggs with `egg list`
- **THEN** the egg catalog renders and egg actions follow the caller's permissions

### Requirement: Monitoring category sections
The Monitoring category SHALL contain Audit Logs and Health. Monitoring and Webhooks SHALL stay out of navigation until their capabilities are integrated, and their routes SHALL render to-be-constructed placeholders with no API calls; Audit Logs and Health SHALL remain reachable under their permissions.

#### Scenario: Monitoring placeholder
- **WHEN** an administrator opens the Monitoring route directly
- **THEN** a to-be-constructed empty state appears without API calls or controls

#### Scenario: Webhooks placeholder
- **WHEN** an administrator opens the Webhooks route directly
- **THEN** a to-be-constructed empty state appears over a blurred inert table and no webhook API requests are made

#### Scenario: Audit Logs remains reachable
- **WHEN** an administrator opens Audit Logs under Monitoring
- **THEN** the unified Audit Logs screen renders

#### Scenario: Panel operations screens are reachable
- **WHEN** an administrator holds the matching permission
- **THEN** Health and Webhooks appear under Monitoring and open their screens

### Requirement: Limits & Security screen
The Limits & Security screen at `/admin/settings/limits` SHALL group Container limits, Login security, Activity, Maintenance, and Notifications as separate cards. Saving SHALL persist the container limits, login security, and activity panel settings fields and the login throttling policy together; the maintenance toggle SHALL call the panel maintenance endpoint immediately. It SHALL NOT render update controls, update status, or update requests.

#### Scenario: Limits are grouped by category
- **WHEN** an administrator opens Limits & Security
- **THEN** rate limits, backup throttling, and transfer batch timeout appear in a Container limits card, captcha and login throttling appear in a Login security card, activity retention and administrator activity visibility appear in an Activity card, a Maintenance card shows the maintenance toggle, and no page-level tabs are shown

#### Scenario: Rate limits share one set of column headings
- **WHEN** an administrator opens Limits & Security
- **THEN** the rate limits appear as rows under visible Action, Limit, and Period (seconds) headings, without a description repeated on each row

#### Scenario: Notifications is a placeholder
- **WHEN** an administrator opens Limits & Security
- **THEN** a Notifications card shows a To be constructed empty state with no webhook timeout or retention controls and no notification API requests, owned by `add-server-notifications`

#### Scenario: Saving limits updates both endpoints
- **WHEN** an administrator changes a rate limit, the login ban duration, and activity retention and saves
- **THEN** the panel settings request carries the container limit, login security, and activity fields and the login throttle request carries the attempt and ban values, with no webhook timeout or dashboard update entry field

#### Scenario: Maintenance toggles without update controls
- **WHEN** an administrator toggles Maintenance mode
- **THEN** the panel maintenance request carries the new state and no update buttons, update status, or update requests are rendered

## ADDED Requirements

### Requirement: Compact node detail
The node detail screen SHALL show the node's first IP address with a control that reveals the remaining addresses, and SHALL show collected log lines only after diagnostics have been collected.

#### Scenario: Long address lists stay collapsed
- **WHEN** an administrator opens a node that reports eleven IP addresses
- **THEN** the first address and a `10 more` control appear, and choosing it lists every address

#### Scenario: Log lines appear after collection
- **WHEN** an administrator opens a node and then chooses Collect diagnostics
- **THEN** no log lines panel appears before the collection and the returned log lines appear after it

## REMOVED Requirements

### Requirement: Billing category sidebar mock
**Reason**: Billing is outside the product scope, and five navigation entries that open empty pages crowd the sidebar.
**Migration**: The billing routes stay reserved and inert under "No control without a backend"; the change that adds billing also adds its navigation category.

### Requirement: To-be-constructed navigation entries
**Reason**: Unbuilt sections no longer appear in navigation.
**Migration**: Reserved routes follow "No control without a backend"; each capability adds its navigation entry when it lands.
