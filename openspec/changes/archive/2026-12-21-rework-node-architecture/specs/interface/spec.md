# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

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
