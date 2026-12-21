# Spec Delta

## MODIFIED Requirements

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
