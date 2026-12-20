# Interface Specification

## Purpose

The shared visual language, component patterns, and application shells every panel screen uses, so new interfaces stay consistent with the rest of the panel and with each other.

## Requirements

### Requirement: Shared interface primitives
The interface SHALL build screens from shared primitives: a page header with a title, optional description, and actions; a bordered surface; settings groups and rows with the label and description on the left and the control on the right; empty states with a centered icon, title, description, and optional action; and summary cards that reserve color for key details. Screens SHALL reuse these primitives instead of introducing one-off styles for the same patterns.

#### Scenario: Settings rows align controls
- **WHEN** an administrator opens General Settings
- **THEN** branding and appearance settings appear as grouped rows with labels and descriptions on the left and controls on the right

#### Scenario: Empty state explains the next action
- **WHEN** a user opens the dashboard with no servers
- **THEN** an empty state shows an icon, title, explanation, and a create action

#### Scenario: Key details carry color
- **WHEN** the dashboard summarizes servers, running servers, and failing servers
- **THEN** each summary card presents its value with a distinct semantic tone while the surrounding surface stays neutral

### Requirement: Page-level navigation avoids tabs
Screens SHALL NOT use tab bars for page-level navigation. Settings and organization navigation SHALL use vertical navigation link lists, administration navigation SHALL use collapsible category buttons, and long settings pages SHALL use stacked sections, so related controls remain reachable without switching tabs or tab-like horizontal strips.

#### Scenario: General Settings has no tabs
- **WHEN** an administrator opens General Settings
- **THEN** branding, authentication providers, LDAP, login throttling, and support access are all reachable without a tab bar

#### Scenario: Platform has no tabs
- **WHEN** an administrator opens Platform
- **THEN** plans, API credentials, notices, email, VirtAI, recipes, and hooks appear as stacked sections without a tab bar

#### Scenario: Settings navigation uses links
- **WHEN** a user opens account settings
- **THEN** account, security, appearance, and organizations appear as a vertical navigation link list rather than tabs

### Requirement: Authenticated application shell
The authenticated interface outside administration SHALL render a sidebar with the brand home link, primary navigation, and one account and organization menu at the bottom. Primary navigation SHALL list a collapsible Servers category (Virtual machines, Containers) and Settings. The Dashboard page SHALL NOT appear as a sidebar navigation entry; it SHALL be reached by clicking the brand name or logo. The account and organization menu SHALL be the only account menu outside administration, holding both the account actions and the organization list.

#### Scenario: Sidebar layout
- **WHEN** a signed-in user opens the dashboard
- **THEN** the sidebar lists Servers and Settings plus the single account and organization menu at the bottom, and no separate account menu appears in a topbar

#### Scenario: Brand link opens the dashboard
- **WHEN** a user clicks the brand name or logo in the sidebar
- **THEN** the Dashboard page opens

#### Scenario: Account menu holds account and organization actions
- **WHEN** the user opens the account and organization menu
- **THEN** the menu shows the account identity, Personal before the account's organizations with create and manage actions, Account, Security, Appearance, Organizations, Admin Dashboard for an administrator, Theme, API Keys, Language, and Logout

#### Scenario: Admin entry only for administrators
- **WHEN** an administrator opens the account and organization menu
- **THEN** Admin Dashboard appears between Organizations and Theme, and a regular member does not see it

#### Scenario: Organization list lives in the account menu
- **WHEN** a user opens the account and organization menu at the bottom of the sidebar
- **THEN** Personal appears before the account's organizations, and creating or managing an organization is available

### Requirement: Dedicated administration shell
Administration routes SHALL render a dedicated shell that replaces the normal sidebar and organization switcher. The administration sidebar SHALL show the brand home link, permission-filtered categories whose headers are collapsible buttons with nested navigation links, the link back to the normal dashboard, and the account menu at the bottom; it SHALL NOT show an Overview navigation entry, and the back link SHALL NOT live in the topbar. A non-administrator SHALL be kept out.

#### Scenario: Administration replaces the normal shell
- **WHEN** an administrator opens an administration screen
- **THEN** the normal sidebar and organization switcher are absent, the administration navigation is present, Back to dashboard is in the sidebar, and the account menu is at the bottom of the sidebar

#### Scenario: Brand link opens the administration overview
- **WHEN** an administrator clicks the brand name or logo in the administration sidebar
- **THEN** the administration overview opens

#### Scenario: No Overview navigation entry
- **WHEN** an administrator opens the administration navigation
- **THEN** Overview is not listed and the brand link is the way back to the administration overview

#### Scenario: Categories are collapsible buttons
- **WHEN** an administrator opens the administration navigation
- **THEN** categories are buttons that expand and collapse their nested section links, and the active section's category is open

#### Scenario: Categories group related sections
- **WHEN** an administrator opens the System category
- **THEN** General Settings, Platform, Clustering, and Panel appear together under that category

#### Scenario: Media category groups media sections
- **WHEN** an administrator opens the Media category
- **THEN** OS Templates, ISOs, and Media Groups appear as its sections

#### Scenario: Categories follow permissions
- **WHEN** an administrator lacks permission for every section of a category
- **THEN** that category is not offered, and categories only list the sections the caller may use

#### Scenario: Non-admin kept out
- **WHEN** a non-administrator navigates to an administration route
- **THEN** the interface redirects them to the normal dashboard without rendering the administration shell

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
Administration data lists SHALL use the shared ReUI data grid instead of ad hoc table styles, and rows representing accounts or organization members SHALL show the user's avatar beside their identity.

#### Scenario: Users appear with avatars
- **WHEN** an administrator opens the users screen
- **THEN** each account row shows its user avatar next to the email and username

#### Scenario: Organization members show avatars
- **WHEN** an administrator inspects an organization
- **THEN** member rows show the user's avatar and account email instead of only a raw user id

#### Scenario: Nodes and roles use the data grid
- **WHEN** an administrator opens the nodes or access control screen
- **THEN** the node and role lists render in the shared data grid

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
