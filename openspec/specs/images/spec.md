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
An administrator SHALL add a template from a URL or an existing file, edit its metadata, and delete a template. Deleting a template in use by a server SHALL be refused unless forced. Template downloads SHALL run as tasks and report progress. A template SHALL record its virtualization kind and filename, and duplicate filenames SHALL be refused.

#### Scenario: Add template by URL
- **WHEN** an administrator adds a template URL
- **THEN** the download runs as a task and the template appears when complete

#### Scenario: Delete template in use refused
- **WHEN** an administrator deletes a template used by a server
- **THEN** the response is 409 unless force is set

#### Scenario: Duplicate template filename refused
- **WHEN** an administrator adds a template whose filename already exists
- **THEN** the response is 409

#### Scenario: Missing virtualization kind rejected
- **WHEN** an administrator adds a template without a virtualization kind
- **THEN** the response is 422

### Requirement: Node media removal on delete
Deleting a template SHALL remove its image and aliases from each node, and deleting an ISO SHALL remove its volume from each node. A node that cannot be reached or does not serve media SHALL NOT prevent the deletion from completing.

#### Scenario: Delete removes the node image
- **WHEN** an administrator deletes a template that was downloaded to a node
- **THEN** the node's image and its alias are removed, and a template with the same name can be added again

#### Scenario: Delete survives an unreachable node
- **WHEN** an administrator deletes a template while a node is unreachable
- **THEN** the template is removed from the panel

### Requirement: Distributions
An administrator SHALL manage distributions (name, short name, description, logo, screenshot) and associate templates with them. The distribution artwork SHALL be used automatically for its templates in the Operating Systems grid, with a generic fallback when absent. A distribution referenced by a template SHALL NOT be deleted.

#### Scenario: Distribution added
- **WHEN** an administrator adds a distribution
- **THEN** it appears in the distribution list and can be selected for templates

#### Scenario: Distribution in use protected
- **WHEN** an administrator deletes a distribution used by a template
- **THEN** the response is 409

#### Scenario: Distribution artwork is used automatically
- **WHEN** an operating system template belongs to a distribution with artwork
- **THEN** the Operating Systems grid shows that artwork for the template

#### Scenario: Generic artwork is the fallback
- **WHEN** an operating system template has no distribution artwork
- **THEN** the Operating Systems grid shows the generic operating-system image

### Requirement: Image selection at creation
Creating a server SHALL require choosing an available template or image for the selected node and kind. A request naming an unknown or unavailable template SHALL be rejected with 422. The created server SHALL record the template it came from.

#### Scenario: Create from template
- **WHEN** a user creates a server choosing an available template
- **THEN** the server record names the template and the node creates from it

#### Scenario: Unknown template rejected
- **WHEN** a user creates a server naming a template not on the node
- **THEN** the response is 422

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
