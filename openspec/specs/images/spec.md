# Images Specification

## Purpose

The library of OS templates and distributions used to create and rebuild servers.

## Requirements

### Requirement: OS template catalog
The panel SHALL list OS templates with their name, distribution, version, architecture, format, and availability per node. Administrators SHALL filter templates by distribution, architecture, and node. Users SHALL list only templates enabled for their plan and role.

#### Scenario: Administrator lists templates
- **WHEN** an administrator opens the template browser
- **THEN** templates appear with distribution, version, architecture, and node availability

#### Scenario: User sees enabled templates
- **WHEN** a user lists templates
- **THEN** only templates allowed for their plan appear

### Requirement: Create template from server
An administrator SHALL create a template from a server, naming it and optionally a description. The operation SHALL capture the server's disks as a template and SHALL fail if the server is invalid or the name is missing. The new template SHALL become available in the catalog after the node confirms it.

#### Scenario: Template created
- **WHEN** an administrator creates a template from a stopped server
- **THEN** the template appears in the catalog and can be used to create a server

#### Scenario: Snapshot failure aborts template
- **WHEN** the server disks cannot be captured
- **THEN** the template is not created and the node's error is returned

#### Scenario: Template creation is a task
- **WHEN** an administrator starts template creation
- **THEN** a task is recorded and its progress is visible

#### Scenario: Missing name rejected
- **WHEN** an administrator creates a template without a name
- **THEN** the response is 422

### Requirement: Template management

An administrator SHALL add a template from a URL, an existing file, or an Incus image alias, edit its metadata, and delete a template. Deleting a template in use by a server SHALL be refused unless forced. Template downloads SHALL run as tasks and report progress. A template SHALL record its virtualization kind, filename, and `download_mode` (`dynamic` or `all_nodes`), and duplicate filenames SHALL be refused.

#### Scenario: Add template by URL

- **WHEN** an administrator adds a template URL
- **THEN** the template uses the `all_nodes` download mode, the download runs as a task, and the template appears when complete

#### Scenario: Delete template in use refused

- **WHEN** an administrator deletes a template used by a server
- **THEN** the response is 409 unless force is set

#### Scenario: Duplicate template filename refused

- **WHEN** an administrator adds a template whose filename already exists
- **THEN** the response is 409

#### Scenario: Missing virtualization kind rejected

- **WHEN** an administrator adds a template without a virtualization kind
- **THEN** the response is 422

#### Scenario: Add template from Incus image

- **WHEN** an administrator adds a template from an Incus image alias
- **THEN** the template records the alias and defaults to the `dynamic` download mode without a node download

### Requirement: Node media removal on delete
Deleting a template SHALL remove its image and aliases from each node, and deleting an ISO SHALL remove its volume from each node. A node that cannot be reached or does not serve media SHALL NOT prevent the deletion from completing.

#### Scenario: Delete removes the node image
- **WHEN** an administrator deletes a template that was downloaded to a node
- **THEN** the node's image and its alias are removed, and a template with the same name can be added again

#### Scenario: Delete survives an unreachable node
- **WHEN** an administrator deletes a template while a node is unreachable
- **THEN** the template is removed from the panel

### Requirement: Image selection at creation

Creating a server SHALL require choosing an available template or image for the selected node and kind. An `all_nodes` template SHALL be available only on nodes that confirmed its download; a `dynamic` Incus template SHALL be available on any node and SHALL use `images:<alias>` as the server image so the node pulls it dynamically. A request naming an unknown or unavailable template SHALL be rejected with 422. The created server SHALL record the template it came from.

#### Scenario: Create from template

- **WHEN** a user creates a server choosing an available template
- **THEN** the server record names the template and the node creates from it

#### Scenario: Unknown template rejected

- **WHEN** a user creates a server naming a template not on the node
- **THEN** the response is 422

#### Scenario: All-nodes template requires node availability

- **WHEN** a user creates a server from an `all_nodes` template on a node that has not confirmed the download
- **THEN** the response is 422

#### Scenario: All-nodes template creates on a confirming node

- **WHEN** a user creates a server from an `all_nodes` template on a node that confirmed the download
- **THEN** the request is accepted and the node creates from the template

#### Scenario: Dynamic Incus template works on any node

- **WHEN** a user creates a server from a `dynamic` Incus template on a node that never downloaded it
- **THEN** the request is accepted and the server image is `images:<alias>`

### Requirement: Template events
Creating, adding, editing, downloading, and deleting a template SHALL each record an activity event.

#### Scenario: Template deletion logged
- **WHEN** an administrator deletes a template
- **THEN** a template deletion activity record exists

### Requirement: Template virtualization kind
Every template SHALL record its virtualization kind, `vm` or `container`, defaulting to `vm` for stored templates without one. Adding a template SHALL require a known kind and reject a missing or unknown kind with 422. The template view SHALL expose the kind and the list SHALL accept a `kind` filter.

#### Scenario: Missing or unknown kind rejected
- **WHEN** an administrator adds a template without a kind or with an unknown kind
- **THEN** the response is 422

#### Scenario: Template list filters by kind
- **WHEN** a caller lists templates with `kind=container`
- **THEN** only container templates are returned and each template carries its kind

### Requirement: Downloaded image matches the template kind
A node downloading a template from an Incus image alias SHALL request the image of the template's virtualization kind: a VM template downloads the virtual-machine image and a container template downloads the container image, so an alias published for both kinds stores the image the template promises.

#### Scenario: Shared alias stores the virtual-machine image
- **WHEN** a VM template is downloaded from an Incus alias that publishes both a container and a virtual-machine image
- **THEN** the node stores the virtual-machine image under the template

#### Scenario: Container template stores the container image
- **WHEN** a container template is downloaded from an Incus alias
- **THEN** the node stores the container image under the template

### Requirement: Incus OS image catalog

The panel SHALL expose the Linux Containers curated OS image catalog for a node, with each entry's distribution, release, variant, architecture, alias, and VM and container support. The catalog endpoint SHALL require `media list`, honor node visibility, support search, filters, and pagination over the entry text, and serve as the source for Local template auto-fill.

#### Scenario: Administrator lists a node catalog

- **WHEN** an administrator holding `media list` requests the OS image catalog for a visible node
- **THEN** the response lists the node's curated entries with distribution, release, variant, architecture, alias, VM support, and container support

#### Scenario: Catalog search and filters

- **WHEN** an administrator searches or filters the catalog by distribution, release, variant, architecture, or alias
- **THEN** only matching entries appear in the requested page and the response reports the total matching count

#### Scenario: Hidden node refused

- **WHEN** a caller requests the OS image catalog for a node they cannot see
- **THEN** the response is 404 naming the node

#### Scenario: Malformed node id rejected

- **WHEN** a caller requests the OS image catalog with a malformed node id
- **THEN** the response is 400

#### Scenario: Catalog unavailable

- **WHEN** the node reports the curated catalog unavailable
- **THEN** the response is 503 with the reason

#### Scenario: Catalog feeds Local template auto-fill

- **WHEN** an administrator chooses a catalog entry in the image picker popup while adding a Local template
- **THEN** the popup closes and the sheet fills the template's name, distribution, release, variant, architecture, kind, and format from that entry

### Requirement: Local template metadata

A Local template SHALL record distribution, release (`version` in the API), variant, architecture, format, virtualization kind, optional media group, status, `download_mode` (`dynamic` or `all_nodes`), and, when created from an Incus image, the Incus alias. `dynamic` SHALL be valid only for Incus-sourced templates. Media groups SHALL control visibility only and SHALL carry no artwork. Template artwork SHALL come from the template's distribution with a generic fallback when absent.

#### Scenario: Template metadata is stored and returned

- **WHEN** an administrator creates a Local template with distribution, release, variant, architecture, format, kind, and download mode
- **THEN** the template view returns those values, with `version` carrying the release and `variant` and `download_mode` exposed separately

#### Scenario: Incus template keeps its alias

- **WHEN** an administrator creates a Local template from an Incus catalog entry
- **THEN** the template stores the Incus image alias and variant alongside its distribution, release, architecture, format, kind, and download mode

#### Scenario: All-nodes template downloads to every node

- **WHEN** an administrator creates a template with download mode `all_nodes`
- **THEN** the template download runs on every node as a task and the template becomes available on each node that confirms the download

#### Scenario: Dynamic URL or file template rejected

- **WHEN** an administrator creates a URL- or file-sourced Local template with download mode `dynamic`
- **THEN** the response is 422

#### Scenario: Invalid download mode rejected

- **WHEN** an administrator creates a Local template with a download mode other than `dynamic` or `all_nodes`
- **THEN** the response is 422

#### Scenario: Media group controls visibility only

- **WHEN** a Local template belongs to a media group
- **THEN** the group restricts who can see the template and does not change the template's artwork

#### Scenario: Local template artwork comes from its distribution

- **WHEN** a Local template's distribution has artwork
- **THEN** the Operating Systems grid shows that artwork for the template

#### Scenario: Local template artwork falls back to generic

- **WHEN** a Local template's distribution has no artwork
- **THEN** the Operating Systems grid shows the generic operating-system image

### Requirement: Incus-sourced local template creation

The panel SHALL create a Local template from an Incus catalog entry, storing the entry's alias and variant, auto-filling metadata, and accepting a `download_mode` of `dynamic` (the default) or `all_nodes`. Dynamic templates are stored without node downloads and are usable on any node; all-nodes templates pull the image on nodes and record a download task. Template requests SHALL carry `source_kind` (`url`, `file`, or `incus`), and an unknown source kind SHALL be rejected with 422.

#### Scenario: Incus template auto-fills metadata

- **WHEN** an administrator selects a node and a catalog entry in the Add local template wizard
- **THEN** the sheet fills name, distribution, release, variant, architecture, kind, and format from the entry

#### Scenario: Incus template defaults to dynamic

- **WHEN** the administrator submits an Incus-sourced template without choosing a download mode
- **THEN** the template stores the `dynamic` download mode and no node download runs

#### Scenario: Incus template records a download task

- **WHEN** the administrator submits the Incus-sourced template with the `all_nodes` download mode
- **THEN** the template stores the Incus alias and variant and a template download task is recorded

#### Scenario: Dynamic Incus template skips node downloads

- **WHEN** the administrator submits an Incus-sourced template with the `dynamic` download mode
- **THEN** the template stores the alias and variant without a node download task and is usable on any node

#### Scenario: Node pulls the Incus image

- **WHEN** the node receives the template download with `source_kind` `incus` and the alias
- **THEN** it requests the image from the Incus image source instead of fetching a URL and reports progress and completion

#### Scenario: Unknown source kind rejected

- **WHEN** an administrator posts a template with a source kind other than `url`, `file`, or `incus`
- **THEN** the response is 422
