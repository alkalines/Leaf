## MODIFIED Requirements

### Requirement: Administration shell navigation
Administration routes SHALL render a dedicated shell replacing the normal sidebar and organization switcher. Its sidebar SHALL show the brand home link, the dashboard link directly below it, permission-filtered collapsible category buttons with nested section links, with no root links outside categories, and the account menu at the bottom. The content area SHALL start with the page content, without a top bar above it. It SHALL NOT show an Overview entry. A non-administrator SHALL be kept out.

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

### Requirement: Neutral table actions
Data table header actions SHALL use the neutral outline button style, except one primary action per table: the action that sets the primary variant explicitly, or else the first action that adds or creates a record.

#### Scenario: Add actions are neutral
- **WHEN** a table defines several header actions without an explicit variant
- **THEN** every action except the first create action renders in the neutral outline style rather than the accent color

#### Scenario: Create action is primary
- **WHEN** an administrator opens Nodes
- **THEN** Add node renders in the primary style and the toolbar controls stay neutral

#### Scenario: One primary action per table
- **WHEN** a table offers several create actions, such as Storage with Add pool, Add storage server, and Add volume
- **THEN** only the first renders in the primary style and the others render neutral

## ADDED Requirements

### Requirement: Compact table header
A data table header SHALL show its toolbar controls (Search, Advanced search, and Columns) as one group of icon-only buttons named by tooltips and accessible names. A table SHALL NOT render a description under its title. A table that is the only content under a page header SHALL hide its title visually and keep it as the table's accessible heading.

#### Scenario: Toolbar controls are icon buttons
- **WHEN** a user opens the table toolbar
- **THEN** Search, Advanced search, and Columns render as one group of icon-only buttons whose accessible names and tooltips are Search, Advanced search, and Columns

#### Scenario: Tables carry no description
- **WHEN** a user opens any data table
- **THEN** the table header shows at most the table title and the toolbar, without a description line

#### Scenario: Single table under a page header hides its title
- **WHEN** an administrator opens Nodes, whose page header already names the screen
- **THEN** the table header shows only the toolbar, and the table title remains available as its accessible heading

### Requirement: Compact summary cards
A summary card SHALL show its icon inline beside the label without a background tile, and SHALL show a hint only when the hint adds information the label and value do not already state.

#### Scenario: Summary cards stay compact
- **WHEN** a user opens the dashboard or the administration overview
- **THEN** each summary card shows its icon inline beside the label without a tile, the Errors and Stopped cards show no hint restating their label, count hints read "N total", and the administration Notifications value uses the neutral tone
