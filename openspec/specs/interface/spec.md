# Interface Specification

## Purpose

The shared visual language, component patterns, and application shells every panel screen uses, so new interfaces stay consistent with the rest of the panel and with each other.

## Requirements

### Requirement: Shared interface primitives
The interface SHALL build screens from shared primitives: a compact page header with a title, optional description, and actions; a flat neutral bordered surface; settings groups and rows with the label and description on the left and the control on the right; empty states with a centered icon, title, description, and optional action; and neutral summary cards whose color marks only the key value and status. Screens SHALL reuse these primitives rather than one-off styles.

#### Scenario: Settings rows align controls
- **WHEN** an administrator opens Panel Settings
- **THEN** branding and appearance settings appear as grouped rows with labels and descriptions on the left and controls on the right

#### Scenario: Empty state explains the next action
- **WHEN** a user opens the dashboard with no servers
- **THEN** an empty state shows an icon, title, explanation, and a create action

#### Scenario: Key details carry color
- **WHEN** the dashboard summarizes servers, running servers, and failing servers
- **THEN** each summary card presents its value with a distinct semantic tone while the card surface stays neutral

### Requirement: Page-level navigation avoids tabs
Screens SHALL NOT use tab bars for page-level navigation. Settings and organization navigation SHALL use vertical navigation link lists, server navigation SHALL use the server-scoped sidebar of navigation links, administration navigation SHALL use collapsible category buttons, and long settings pages SHALL use stacked sections, so related controls remain reachable without switching tabs or tab-like horizontal strips.

#### Scenario: General Settings has no tabs
- **WHEN** an administrator opens Panel Settings
- **THEN** branding, appearance, display and navigation, and notices are all reachable without a tab bar and one Save button saves the branding and display settings

#### Scenario: Split settings pages have no tabs
- **WHEN** an administrator opens Limits & Security, Container Settings, Authentication, or API Credentials
- **THEN** the page renders its grouped settings cards, tables, or to-be-constructed placeholders without a tab bar

#### Scenario: Platform has no tabs
- **WHEN** an administrator opens Virtualization Settings
- **THEN** recipes, clustering groups, imports, baremetal, load balancers, and passthrough appear as stacked sections without a tab bar and VPS plans, user plans, and VirtAI do not appear

#### Scenario: Settings navigation uses links
- **WHEN** a user opens account settings
- **THEN** account, security, appearance, and organizations appear as a vertical navigation link list rather than tabs

#### Scenario: Operating Systems has no tabs
- **WHEN** an administrator opens Operating Systems
- **THEN** OS Templates and ISOs are reachable without a tab bar and Media Groups open in a dialog

#### Scenario: Audit Logs has no tabs
- **WHEN** an administrator opens Audit Logs
- **THEN** the Audit Logs, Tasks, Alerts, and Panel logs sections are reachable as stacked sections without a tab bar

#### Scenario: Server pages are sidebar links
- **WHEN** a user opens a server
- **THEN** Console, Monitoring, Activity Log, Firewall, Access Control, Volumes & Disks, Backups, and Server settings appear as sidebar links instead of a tab bar

### Requirement: Authenticated application shell
Outside administration the interface SHALL render a sidebar with the brand home link, primary navigation, and one account and organization menu at the bottom. Primary navigation SHALL list a collapsible Servers category (Virtual machines, Containers) and Settings. The brand link opens the Dashboard; the account and organization menu SHALL be the only account menu outside administration, and a regular member SHALL NOT see any administration entry.

#### Scenario: Sidebar layout
- **WHEN** a signed-in user opens the dashboard
- **THEN** the sidebar lists the Servers category with Virtual machines and Containers, Settings, and the single account and organization menu at the bottom, and no separate account menu appears in a topbar

#### Scenario: Servers category splits by kind
- **WHEN** the user opens the Servers category
- **THEN** Virtual machines and Containers appear as its links, and each opens its own list

#### Scenario: Brand link opens the dashboard
- **WHEN** a user clicks the brand name or logo in the sidebar
- **THEN** the Dashboard page opens

#### Scenario: Account menu holds account and organization actions
- **WHEN** the user opens the account and organization menu
- **THEN** the menu shows the account identity, Personal before the account's organizations with create and manage actions, Account, Security, Appearance, Organizations, Admin Dashboard for an administrator, Theme, API Keys, Language, and Logout, with separators between those groups

#### Scenario: Admin entry only for administrators
- **WHEN** an administrator opens the account and organization menu outside administration
- **THEN** Admin Dashboard appears between Organizations and Theme, and a regular member does not see it

#### Scenario: Admin entry leaves administration
- **WHEN** an administrator opens the account menu at the bottom of the administration sidebar
- **THEN** Leave Admin Dashboard appears between Organizations and Theme and returns to the normal dashboard

#### Scenario: Organization list lives in the account menu
- **WHEN** a user opens the account and organization menu at the bottom of the sidebar
- **THEN** Personal appears before the account's organizations, and creating or managing an organization is available

### Requirement: Operational metric overviews
The Dashboard page and the administration overview SHALL present operational metrics instead of lists of categories or navigation entries. The Dashboard SHALL show server and notification metrics, and the administration overview SHALL show the permitted server, node, alert, and notification metrics.

#### Scenario: Dashboard metrics
- **WHEN** a user opens the Dashboard
- **THEN** metrics for Servers up, Errors, Stopped, and Notifications appear

#### Scenario: Administration overview metrics
- **WHEN** an administrator opens the administration overview
- **THEN** operational metrics such as Servers up, Errors, Nodes online, Active alerts, and Notifications appear according to the caller's permissions

#### Scenario: Overview is not a category summary
- **WHEN** an administrator opens the administration overview
- **THEN** category links and section summaries are not rendered in the page body

### Requirement: Consistent data grids and user identity

Administration data lists SHALL use the shared ReUI data grid instead of ad hoc table styles, and rows representing accounts or organization members SHALL show the user's avatar beside their identity. Rows representing operating systems SHALL show operating-system artwork chosen automatically from the template's distribution with a generic fallback when absent; media groups SHALL control visibility only and SHALL NOT override artwork.

#### Scenario: Users appear with avatars

- **WHEN** an administrator opens the users screen
- **THEN** each account row shows its user avatar next to the email and username

#### Scenario: Organization members show avatars

- **WHEN** an administrator inspects an organization
- **THEN** member rows show the user's avatar and account email instead of only a raw user id

#### Scenario: Nodes and roles use the data grid

- **WHEN** an administrator opens the nodes or access control screen
- **THEN** the node and role lists render in the shared data grid

#### Scenario: Operating systems show artwork

- **WHEN** an administrator opens the Operating Systems screen
- **THEN** each Local template and ISO row shows operating-system artwork instead of a user avatar, taken from its distribution with a generic fallback

#### Scenario: Media group overrides artwork

- **WHEN** an operating system belongs to a media group
- **THEN** the row keeps the distribution artwork or generic fallback because media groups carry no artwork and do not override it

#### Scenario: Server storage and backups use the data grid

- **WHEN** a user opens Volumes & Disks or Backups for a server
- **THEN** the list renders in the shared ResourceTable with search and pagination

### Requirement: Interface customization
Installation branding SHALL apply to both the normal and administration shells, and administrators SHALL configure site name, logo, favicon, primary and accent colors, default and forced themes, light and dark availability, avatar provider, and attribution visibility from General Settings.

#### Scenario: Branding reaches administration
- **WHEN** an administrator changes the site name and colors
- **THEN** both the normal and administration shells render the configured branding

#### Scenario: Theme defaults apply to the shells
- **WHEN** an administrator sets a default or forced theme
- **THEN** both shells and the sign-in view follow that appearance setting

### Requirement: Audit Logs navigation and server activity page
The administration navigation SHALL offer Audit Logs under Monitoring instead of Activity Logs. The server detail Activity Log page SHALL render the server audit feed from `GET /api/v1/servers/{id}/audit-logs` in the shared data grid and SHALL NOT request the legacy activity endpoint.

#### Scenario: Admin navigation names Audit Logs
- **WHEN** an administrator with a log or monitoring permission opens the administration navigation
- **THEN** Audit Logs appears under Monitoring and links to `/admin/audit-logs`

#### Scenario: Server Activity Log reads the audit feed
- **WHEN** a user with activity read opens a server's Activity Log page
- **THEN** the interface requests `/api/v1/servers/{id}/audit-logs` and renders the entries

#### Scenario: Legacy activity endpoint not requested
- **WHEN** the server Activity Log page loads
- **THEN** the interface does not request `/api/v1/servers/{id}/activity`

### Requirement: Minimal visual language
The interface SHALL use a flat, neutral visual language: surfaces share neutral background tokens and are separated by 1px borders, without decorative gradients, shadows, translucency, or blur; shell chrome SHALL be opaque. One brand accent is reserved for primary actions and selection, and semantic colors appear only on status indicators and key values. Radius, spacing, and type scales SHALL come from the shared tokens rather than per-screen values.

#### Scenario: Flat surfaces
- **WHEN** a user opens any screen
- **THEN** cards, panels, and tables use neutral surfaces separated by borders without gradient, shadow, or tinted backgrounds

#### Scenario: Single accent
- **WHEN** a screen renders primary actions and selection
- **THEN** only the primary and accent tokens color them while non-status surfaces stay neutral

#### Scenario: Status color is meaningful
- **WHEN** a server is running or failing
- **THEN** its status indicator and metric value carry the semantic color while the surrounding surface stays neutral

#### Scenario: Opaque chrome
- **WHEN** a user scrolls a page
- **THEN** the sidebar and header stay solid without translucent or blurred backgrounds

#### Scenario: Restrained motion
- **WHEN** a menu, dialog, or screen updates
- **THEN** motion is limited to brief color or opacity feedback, and no slide, zoom, scale, or transform transition runs

### Requirement: Concise interface copy
Interface text SHALL be concise and direct: titles and labels name the thing or action in sentence case, descriptions state what a control does or when to use it in one sentence, and screens SHALL NOT contain marketing prose, filler, or repeated labels.

#### Scenario: Settings row copy
- **WHEN** an administrator opens a settings row
- **THEN** the label names the setting and the description states its effect without restating the label

#### Scenario: Empty state copy
- **WHEN** a screen has nothing to show
- **THEN** the empty state states the reason and the next action without promotional wording

### Requirement: Administration shell navigation
Administration routes SHALL render a dedicated shell replacing the normal sidebar and organization switcher. Its sidebar SHALL show the brand home link, the dashboard link directly below it, permission-filtered collapsible category buttons with nested section links, with no root links outside categories, and the account menu at the bottom. It SHALL NOT show an Overview entry or put the back link in the topbar. A non-administrator SHALL be kept out.

#### Scenario: Administration replaces the normal shell
- **WHEN** an administrator opens an administration screen
- **THEN** the normal sidebar and organization switcher are absent, the administration navigation is present, Back to dashboard sits directly below the brand link before the navigation, and the account menu is at the bottom of the sidebar

#### Scenario: Brand link opens the administration overview
- **WHEN** an administrator clicks the brand name or logo in the administration sidebar
- **THEN** the administration overview opens

#### Scenario: No Overview navigation entry
- **WHEN** an administrator opens the administration navigation
- **THEN** Overview is not listed and the brand link is the way back to the administration overview

#### Scenario: Categories are collapsible buttons
- **WHEN** an administrator opens the administration navigation
- **THEN** categories are buttons that expand and collapse their nested section links, the active section's category is open, and any open category can be collapsed even when it holds the active section

#### Scenario: Categories group related sections
- **WHEN** an administrator opens the Settings category
- **THEN** Panel Settings, Authentication, Mail, Backup Settings, Virtualization Settings, Container Settings, Limits & Security, API Credentials, and Access Controls appear together under that category

#### Scenario: Only the active settings section is selected
- **WHEN** an administrator opens a Settings subpage such as Container Settings
- **THEN** that subpage's link is active and Panel Settings is not active

#### Scenario: Servers category groups server sections
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Containers, Eggs, Operating Systems, and Backups appear as its sections

#### Scenario: Categories follow permissions
- **WHEN** an administrator lacks permission for every section of a category
- **THEN** that category is not offered, and categories only list the sections the caller may use

#### Scenario: No root links outside categories
- **WHEN** an administrator opens the administration navigation
- **THEN** Audit Logs appears inside the Monitoring category and no root Audit Logs link appears outside the categories

#### Scenario: Non-admin kept out
- **WHEN** a non-administrator navigates to an administration route
- **THEN** the interface redirects them to the normal dashboard without rendering the administration shell

### Requirement: Administration search bar
The administration shell SHALL place a single search field with a search icon in the sidebar directly below the Back to dashboard link and above the navigation categories. Typing SHALL query the universal search endpoint and show matching servers, users, nodes, templates, ISOs, IP pools, and IP addresses; selecting a result SHALL open the matching administration screen. An empty field SHALL make no request.

#### Scenario: Search sits between the back link and the categories
- **WHEN** an administrator opens an administration screen
- **THEN** one search field with a search icon appears below Back to dashboard and above the category navigation

#### Scenario: Search queries the universal endpoint
- **WHEN** an administrator types a term into the administration search field
- **THEN** the interface requests the universal search endpoint with that term and lists the matching results with their kind labels

#### Scenario: Selecting a result opens its screen
- **WHEN** an administrator selects a server, node, user, template, ISO, IP pool, or IP address result
- **THEN** the interface opens the matching server, node detail, users, operating systems, or network screen

#### Scenario: Empty search makes no request
- **WHEN** the administration search field is empty
- **THEN** no search request is sent and no results panel is shown

### Requirement: Server-scoped navigation
Opening a server SHALL replace the sidebar with a server-scoped navigation: the brand home link, a link back to the server's kind list, the server's page links filtered by kind and the caller's server access, and the account and organization menu. The server's name, status, power button group, and live usage values SHALL appear only on the Console page. Server pages SHALL be routes filtered by the caller's server access, not tabs.

#### Scenario: Virtual machine sidebar
- **WHEN** a user opens a virtual machine
- **THEN** the sidebar shows Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, Operating system, Server settings, and Rescue, and does not show Startup, Databases, Network, Containers, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Container sidebar
- **WHEN** a user opens a container
- **THEN** the sidebar shows Console, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, and Server settings, and does not show Containers, Rescue, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Pages follow server access
- **WHEN** a subuser lacks a page's server permission
- **THEN** that page link is not offered and its controls are hidden

#### Scenario: No separate firewall, allocation, notification, or transfer pages
- **WHEN** a user opens any server
- **THEN** Firewall, Allocations, Mounts, Notifications, Transfers, and Webhooks are not offered in the sidebar; firewall and allocations appear in Network, mounts in Volumes & Disks, and notifications in Server settings

#### Scenario: Global links removed from the server sidebar
- **WHEN** a user opens any server
- **THEN** Servers and Settings are not shown in the server sidebar, and the account and organization menu remains at the bottom

#### Scenario: Sidebar omits server identity, power, and usage
- **WHEN** a user opens any server
- **THEN** the sidebar shows only the back link and page links, without the server name, status, power button group, or usage tiles

#### Scenario: Server pages are routes
- **WHEN** a user opens a server's Files, Network, or Server settings page
- **THEN** the page renders at its own route without a tab bar

#### Scenario: Wrong kind route returns to Console
- **WHEN** a container is opened at the Rescue route or a virtual machine is opened at Startup, Databases, or Network
- **THEN** the server's Console opens

### Requirement: Server page set
Every server SHALL have Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, and Server settings pages; containers and game servers SHALL also have Network, Databases, and Startup; virtual machines SHALL have Rescue.

#### Scenario: Console is the server index
- **WHEN** a user opens a server
- **THEN** the Console page renders the server header and the console without usage charts or a specification summary

#### Scenario: Monitoring is a server page
- **WHEN** a user opens a server
- **THEN** Monitoring is offered in the sidebar and opens stacked usage charts with a Time range Select

#### Scenario: Storage and backups are server pages
- **WHEN** a user opens a server
- **THEN** Volumes & Disks and Backups are offered in the sidebar and open their own routes, and Volumes & Disks lists the server's mounts with its volumes and disks

#### Scenario: Parity pages are server pages
- **WHEN** a user with the required server access opens Files or Schedules, or opens Databases or Startup on a container or game server
- **THEN** each renders at its own route without tabs

#### Scenario: Sections live inside Network and Server settings
- **WHEN** a user with the required access opens a server
- **THEN** the Firewall and Allocations sections appear on the Network page for container and game servers, mounts appear in the Volumes & Disks table, and the Notifications placeholder card appears in Server settings, with no Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks page offered

#### Scenario: Container has no Containers page
- **WHEN** a user opens a container
- **THEN** no Containers page is offered or routed

### Requirement: Server-driven data grids
Administration data lists SHALL read their rows from the resource's dedicated endpoint with server-side pagination, search, and filters. Each request SHALL carry the page, page size, and search term, and the grid SHALL show the total reported by the response metadata. A single-endpoint list SHALL NOT fetch every page to paginate in the browser; a list merging several endpoints or an embedded array MAY paginate in memory.

#### Scenario: More rows than one page
- **WHEN** an administrator opens a list with more rows than the page size
- **THEN** the grid shows the first page and the total, and the next page is fetched from the server when requested

#### Scenario: Page size selection
- **WHEN** an administrator opens a data grid
- **THEN** the grid starts at 50 rows per page and offers 25, 50, 100, 150, 200, and a custom row count, and choosing one requests that page size from the server
#### Scenario: Search filters on the server
- **WHEN** an administrator types a search term in a list toolbar
- **THEN** the grid requests the list with the search term and shows only matching rows from the server

#### Scenario: Loading shows placeholders
- **WHEN** a data grid loads its first page
- **THEN** the grid shows skeleton rows and pagination placeholders instead of a spinner, and keeps existing rows visible while loading another page or search

#### Scenario: Search stays inside the caller's scope
- **WHEN** a caller searches a list for a row they are not allowed to see
- **THEN** the response omits that row and the list only returns rows the caller may read

#### Scenario: No generic query endpoint
- **WHEN** a screen queries a resource list
- **THEN** it calls that resource's own endpoint, which enforces the permission and visibility rules for that resource

#### Scenario: Merged lists search and paginate their rows
- **WHEN** an administrator opens a table that merges rows from several endpoints
- **THEN** the table searches and paginates across the merged rows and no single endpoint is fetched page by page

### Requirement: Shared data table behavior
Every data table SHALL use the shared table component, which owns its card header, toolbar, table body, empty state, and pagination footer. The table SHALL fit its container without horizontal scrolling, truncating long cell content, and SHALL keep the pagination footer visible in loading, empty, and populated states. A table with no rows SHALL render "This table has no data." where rows normally appear.

#### Scenario: Table fits without horizontal scrolling
- **WHEN** a user opens a data table at any supported width
- **THEN** the table fits its container, long cell values truncate, and no horizontal scrollbar appears

#### Scenario: Empty table keeps its footer
- **WHEN** a table request returns no rows
- **THEN** the table body shows "This table has no data." and the pagination footer with the rows-per-page control remains visible

#### Scenario: Footer alignment is shared
- **WHEN** a user views any data table in loading, empty, or populated state
- **THEN** the rows-per-page control and pagination information share one alignment and spacing

#### Scenario: Row actions are standard
- **WHEN** a table defines row actions
- **THEN** the table generates one overflow menu column at the end of each row without a vertical separator, and a table that passes the opt-out parameter renders no overflow column

#### Scenario: Columns can be hidden from the toolbar
- **WHEN** a user opens the Columns control in the table header
- **THEN** hideable columns appear as checkboxes and toggling one hides or shows that column

#### Scenario: Header actions render as a button group
- **WHEN** a table defines header actions
- **THEN** the toolbar controls and the header actions render together in one button group instead of separate top-level buttons

#### Scenario: Search and advanced search are built in
- **WHEN** a user opens the table toolbar
- **THEN** Search reveals the text search control, Advanced search opens a rule builder for the table's filter fields (derived from its columns unless the screen declares explicit filters), and Columns opens the visibility checklist

#### Scenario: Advanced search applies structured filters
- **WHEN** a user applies advanced search rules
- **THEN** the table sends the structured rules to the resource endpoint and resets to the first page, and the endpoint matches values as data only inside the rows it already authorized

#### Scenario: Unknown advanced filter is rejected
- **WHEN** a request names a field or operator the endpoint's explicit allowlist does not allow
- **THEN** the endpoint rejects it with a validation error instead of applying it

### Requirement: Table action icons
Every data table header action and row overflow action SHALL render an icon before its label.

#### Scenario: Header actions show icons
- **WHEN** a table defines header actions
- **THEN** each action button shows an icon before its label

#### Scenario: Row actions show icons
- **WHEN** a user opens a row's overflow menu
- **THEN** every menu item shows an icon before its label

### Requirement: Neutral table actions
Data table header actions SHALL use the neutral outline button style by default; only an explicitly primary action SHALL use the accent style.

#### Scenario: Add actions are neutral
- **WHEN** a table defines header actions without an explicit variant
- **THEN** each action button renders in the neutral outline style rather than the accent color

### Requirement: Row actions and sheet forms
Administration lists SHALL place row-specific actions in a per-row overflow menu and SHALL place create and edit forms in a side sheet opened from an add button in the list header. Deleting SHALL ask for confirmation in a dialog before the request is sent. A list SHALL NOT render a row of inline action buttons or an always-visible add form above the grid.

#### Scenario: Row overflow menu
- **WHEN** an administrator opens a row's overflow menu
- **THEN** the permitted actions for that row appear, and Delete is the last item

#### Scenario: Add opens a sheet
- **WHEN** an administrator chooses the add button in a list header
- **THEN** a side sheet opens with the create form, and saving closes the sheet and refreshes the list

#### Scenario: Edit opens the same sheet
- **WHEN** an administrator chooses Edit in a row's overflow menu
- **THEN** the side sheet opens prefilled with that row's values and saving updates it

#### Scenario: Delete confirms first
- **WHEN** an administrator chooses Delete in a row's overflow menu
- **THEN** a confirmation dialog appears and the row is removed only after confirming

#### Scenario: Actions follow permissions
- **WHEN** an administrator lacks the permission for an action
- **THEN** that action is not offered in the row menu or the list header

### Requirement: Unified multi-value inputs
Every control that collects multiple values SHALL use the same chip input with removable chips in one bordered field. Typing a value and pressing Enter or leaving the field SHALL add a chip, comma- and newline-separated input SHALL split into chips without duplicates, and Backspace in an empty input SHALL remove the last chip. Labels SHALL NOT include comma-separated instructions, and screens SHALL NOT render a separate multiple-selection dropdown menu.

#### Scenario: Values become chips
- **WHEN** a user types a value and presses Enter or leaves the field
- **THEN** the value appears as a removable chip inside the field and the raw comma-separated string is no longer shown

#### Scenario: Pasted lists split into chips
- **WHEN** a user types or pastes comma- or newline-separated values
- **THEN** each trimmed non-empty value becomes its own chip without duplicates

#### Scenario: Chips can be removed
- **WHEN** a user activates a chip's remove button or presses Backspace in an empty input
- **THEN** that value is removed from the field

### Requirement: Multi-value suggestions
Option-backed multi-value fields SHALL offer filtered suggestions in a dropdown and hide already selected options; free-form fields SHALL accept any non-empty value.

#### Scenario: Option-backed fields suggest choices
- **WHEN** a user focuses a field with known options such as nodes, node groups, or webhook events
- **THEN** a filtered option list appears, selecting an option adds its value as a chip, and already selected options are not offered again

#### Scenario: Free-form fields accept custom values
- **WHEN** a user types a value that is not in the suggestions of a free-form field such as tags or scopes
- **THEN** the typed value is accepted as a chip

#### Scenario: Node restriction keeps region selection
- **WHEN** an administrator chooses a region option in the role node restriction field
- **THEN** every node in that region becomes a chip and the saved value remains the node id list

### Requirement: API keys placeholders
Account Security settings and organization settings SHALL render an inert API keys card with a To be constructed empty state until the API access system lands in `add-api-access`. The cards SHALL expose no create or revoke controls and SHALL make no API key requests.

#### Scenario: Account Security API keys placeholder
- **WHEN** a user opens account Security settings
- **THEN** the API keys card shows To be constructed with no create or revoke controls and no `/api/v1/api-keys` request

#### Scenario: Organization API keys placeholder
- **WHEN** an organization owner opens organization settings
- **THEN** the organization API keys card shows To be constructed with no create or revoke controls and no `/api/v1/organizations/{id}/api-keys` request

### Requirement: IPv6 subnet mode and router prefix controls

The IPv6 subnet sheet SHALL present the subnet mode as a single choice field using the shared select primitive, defaulting to individual addresses, and SHALL show allocated addresses and delegated router prefixes read-only in the sheet's table. For router or mixed subnets the sheet SHALL offer granting a router prefix to a chosen server through a neutral action, and the Network table SHALL show each subnet's mode.

#### Scenario: Subnet mode defaults to individual addresses

- **WHEN** an administrator opens Add IPv6 subnet
- **THEN** the mode select shows individual addresses and the request carries that mode

#### Scenario: Mixed subnet shows and grants router prefixes

- **WHEN** an administrator opens Edit on a mixed-mode IPv6 subnet
- **THEN** the sheet lists its allocated router prefixes, offers a server select, and grants a prefix to the selected server through the router-prefix endpoint

### Requirement: Failure reason in the server sidebar
The server-scoped sidebar SHALL show the server's recorded failure reason as destructive status text below the name and status and above the power button group whenever the server carries one, and SHALL show no failure-reason text when it carries none.

#### Scenario: Failure reason shown in the sidebar
- **WHEN** a user opens a server that carries a failure reason
- **THEN** the sidebar shows that reason below the name and status and above the power button group

#### Scenario: No failure reason shown when absent
- **WHEN** a user opens a server that carries no failure reason
- **THEN** the sidebar shows no failure-reason text

### Requirement: Admin VM row actions

The admin VMs table SHALL place Remove and Force delete in the shared per-row overflow menu for callers holding `server delete`, asking for confirmation in a dialog before sending either request. The table SHALL poll every two seconds while any row reports the `deleting` state.

#### Scenario: Remove confirms first

- **WHEN** an administrator with `server delete` chooses Remove for a VM
- **THEN** a confirmation dialog appears and the normal delete request is sent only after confirming

#### Scenario: Force delete confirms and reports node error

- **WHEN** an administrator with `server delete` chooses Force delete for a VM and confirms
- **THEN** the force delete request is sent, and a warning toast names the returned node error or a success toast appears when there is none

#### Scenario: Delete errors surface

- **WHEN** a Remove or Force delete request fails
- **THEN** the error appears in an alert in the dialog or screen

#### Scenario: Actions follow server delete permission

- **WHEN** an administrator lacks `server delete`
- **THEN** Remove and Force delete are not offered in the row overflow menu

#### Scenario: Deleting rows refresh

- **WHEN** any row in the admin VMs table reports the `deleting` state
- **THEN** the table refetches every two seconds

### Requirement: Local templates section

The Operating Systems screen SHALL stack Local templates and ISOs as `ResourceTable` sections without tabs. Local templates SHALL show distribution, release, variant, architecture, format, kind, media group, and status with OS artwork in the Name column and Delete row actions. Add local template SHALL open a wizard sheet offering Incus Image and URL sources with an Advanced settings accordion for manual metadata, and no separate Distributions or Incus images tables SHALL render.

#### Scenario: Sections stack without tabs

- **WHEN** an administrator opens Operating Systems
- **THEN** Local templates and ISOs render as stacked sections and no page-level tab bar appears

#### Scenario: Local templates table columns and actions

- **WHEN** an administrator views the Local templates table
- **THEN** rows show distribution, release, variant, architecture, format, kind, media group, and status, and Delete is the only row action

#### Scenario: Add local template sheet offers source modes

- **WHEN** an administrator chooses Add local template
- **THEN** a wizard sheet opens with Incus Image and URL choices

#### Scenario: Incus Image opens the image picker popup

- **WHEN** the administrator chooses Incus Image in the wizard
- **THEN** a shadcn Dialog popup opens with a placement node selector, search, and the available distros and images for the selected node

#### Scenario: Incus image auto-fills the form

- **WHEN** the administrator picks a catalog entry in the image picker popup
- **THEN** the popup closes and name, distribution, release, variant, architecture, kind, and format are filled from the entry

#### Scenario: Selected image keeps the sheet minimal

- **WHEN** an Incus image is selected and the popup closes
- **THEN** the sheet shows only the selected image summary, name, download behavior, and media group, with metadata under an Advanced settings accordion

#### Scenario: Advanced settings edits metadata manually

- **WHEN** the administrator expands Advanced settings
- **THEN** distribution, release, variant, architecture, format, kind, and source can be edited manually

#### Scenario: Incus images default to Pull dynamically

- **WHEN** the administrator selects an Incus image
- **THEN** the download behavior defaults to Pull dynamically

#### Scenario: URL mode downloads to all nodes

- **WHEN** the administrator chooses URL mode
- **THEN** the sheet shows the URL field, the download behavior defaults to download to all nodes, and manual metadata stays under Advanced settings

#### Scenario: Catalog error is shown in the sheet

- **WHEN** the node catalog request fails
- **THEN** the popup or sheet shows the error instead of catalog entries and keeps the form open

#### Scenario: Placement error is shown in the popup or sheet

- **WHEN** the placement node request fails
- **THEN** the popup or sheet shows the error and keeps the form open

#### Scenario: No separate sections

- **WHEN** an administrator opens Operating Systems
- **THEN** no OS Templates, Distributions, or Incus images tables render
