## MODIFIED Requirements

### Requirement: Shared interface primitives
The interface SHALL build screens from shared primitives: a page header with a title and actions; a flat neutral bordered surface; titled settings groups whose rows put the label on the left and the control on the right; empty states with a centered icon, a title, and at most one action; and neutral summary cards whose color marks only the key value and status. Screens SHALL reuse these primitives rather than one-off styles.

#### Scenario: Settings rows align controls
- **WHEN** an administrator opens Panel Settings
- **THEN** branding and appearance settings appear as grouped rows with labels on the left and controls on the right

#### Scenario: Empty state explains the next action
- **WHEN** a user opens the dashboard with no servers
- **THEN** an empty state shows an icon, a title, and a create action

#### Scenario: Key details carry color
- **WHEN** the dashboard summarizes servers, running servers, and failing servers
- **THEN** each summary card presents its value with a distinct semantic tone while the card surface stays neutral

### Requirement: Concise interface copy
Interface text SHALL be concise and direct: titles and labels name the thing or action in sentence case, a settings row description states a unit, a limit, or an effect its label does not, and screens SHALL NOT contain marketing prose, filler, or repeated labels. Page headers, settings groups, and form sheets SHALL NOT carry a description; a form sheet that acts on an existing record or selection SHALL name that record or selection under its title.

#### Scenario: Settings row copy
- **WHEN** an administrator opens a settings row
- **THEN** the label names the setting, and a description appears only when it states a unit, a limit, or an effect the label does not

#### Scenario: Empty state copy
- **WHEN** a screen has nothing to show
- **THEN** the empty state states the reason and offers at most one action, without promotional wording

#### Scenario: Page headers carry no description
- **WHEN** a user opens any screen
- **THEN** the page header shows the title and its actions without a description line

#### Scenario: Create sheet shows only its title
- **WHEN** an administrator opens Add node
- **THEN** the sheet shows its title and fields without a sentence restating the title

#### Scenario: Sheet on a record names the record
- **WHEN** an administrator opens Resize volume for `data-1`
- **THEN** the sheet shows `data-1` under its title

#### Scenario: One create action in an empty list
- **WHEN** a user without organizations opens Organizations
- **THEN** Create organization appears once

### Requirement: Shared data table behavior
Every data table SHALL use the shared table component, which owns its card header, toolbar, table body, empty state, and pagination footer. The table SHALL fit its container without horizontal scrolling, truncating long cell content, and SHALL show the pagination footer in loading and populated states and hide it when the table has no rows. A table with no rows SHALL render "This table has no data." where rows normally appear.

#### Scenario: Table fits without horizontal scrolling
- **WHEN** a user opens a data table at any supported width
- **THEN** the table fits its container, long cell values truncate, and no horizontal scrollbar appears

#### Scenario: Empty table keeps its footer
- **WHEN** a table is loading its first page and has no rows yet
- **THEN** the pagination footer stays in place until the request reports whether rows exist

#### Scenario: Table without rows hides its footer
- **WHEN** a table request returns no rows
- **THEN** the table body shows "This table has no data." and no pagination footer appears

#### Scenario: Footer alignment is shared
- **WHEN** a user views any data table in loading or populated state
- **THEN** the rows-per-page control and pagination information share one alignment and spacing

#### Scenario: Row actions are standard
- **WHEN** a table defines row actions
- **THEN** the table generates one overflow menu column at the end of each row without a vertical separator, and a table that passes the opt-out parameter renders no overflow column

#### Scenario: Columns can be hidden from the toolbar
- **WHEN** a user opens the Columns control in the table header
- **THEN** hideable columns appear as checkboxes and toggling one hides or shows that column

#### Scenario: Header actions render as a button group
- **WHEN** a table defines header actions
- **THEN** the header actions render together in one button group with icons and labels, beside the separate group of toolbar controls

#### Scenario: Search and advanced search are built in
- **WHEN** a user opens the table toolbar
- **THEN** Search reveals the text search control, Advanced search opens a rule builder for the table's filter fields (derived from its columns unless the screen declares explicit filters), and Columns opens the visibility checklist

#### Scenario: Advanced search applies structured filters
- **WHEN** a user applies advanced search rules
- **THEN** the table sends the structured rules to the resource endpoint and resets to the first page, and the endpoint matches values as data only inside the rows it already authorized

#### Scenario: Unknown advanced filter is rejected
- **WHEN** a request names a field or operator the endpoint's explicit allowlist does not allow
- **THEN** the endpoint rejects it with a validation error instead of applying it

### Requirement: Server-driven data grids
Administration data lists SHALL read their rows from the resource's dedicated endpoint with server-side pagination, search, and filters. Each request SHALL carry the page, page size, and search term, and the grid SHALL show the total reported by the response metadata. A single-endpoint list SHALL NOT fetch every page to paginate in the browser; a list merging several endpoints or an embedded array MAY paginate in memory.

#### Scenario: More rows than one page
- **WHEN** an administrator opens a list with more rows than the page size
- **THEN** the grid shows the first page and the total, and the next page is fetched from the server when requested

#### Scenario: Page size selection
- **WHEN** an administrator opens a data grid that has rows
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

### Requirement: Administration shell navigation
Administration routes SHALL render a dedicated shell replacing the normal sidebar. Its sidebar SHALL show the brand link, the dashboard link below it, permission-filtered collapsible categories with nested section links, and the account menu at the bottom. Content SHALL start without a top bar. The navigation SHALL NOT show root links, an Overview entry, or a section whose screen is not built. A non-administrator SHALL be kept out.

#### Scenario: Administration replaces the normal shell
- **WHEN** an administrator opens an administration screen
- **THEN** the normal sidebar and organization switcher are absent, the administration navigation is present, Back to dashboard sits directly below the brand link before the navigation, and the account menu is at the bottom of the sidebar

#### Scenario: No top bar above administration content
- **WHEN** an administrator opens an administration screen
- **THEN** the page header is the first element of the content area and no bar labelled Administration appears above it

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
- **THEN** Panel Settings, Authentication, Mail, Backup Settings, Virtualization Settings, Container Settings, Limits & Security, and Access Controls appear together under that category

#### Scenario: Only the active settings section is selected
- **WHEN** an administrator opens a Settings subpage such as Container Settings
- **THEN** that subpage's link is active and Panel Settings is not active

#### Scenario: Servers category groups server sections
- **WHEN** an administrator opens the Servers category
- **THEN** VMs, Eggs, Operating Systems, and Backups appear as its sections

#### Scenario: Categories follow permissions
- **WHEN** an administrator lacks permission for every section of a category
- **THEN** that category is not offered, and categories only list the sections the caller may use

#### Scenario: No root links outside categories
- **WHEN** an administrator opens the administration navigation
- **THEN** Audit Logs appears inside the Monitoring category and no root Audit Logs link appears outside the categories

#### Scenario: Non-admin kept out
- **WHEN** a non-administrator navigates to an administration route
- **THEN** the interface redirects them to the normal dashboard without rendering the administration shell

#### Scenario: Unbuilt sections are not offered
- **WHEN** a root administrator opens the administration navigation
- **THEN** Monitoring, Firewalls, Webhooks, API Credentials, Containers, and the Billing category are not listed, and the Monitoring category still lists Audit Logs and Health
