# Spec Delta

## MODIFIED Requirements

### Requirement: Template management
An administrator SHALL add a template from a URL or an existing file, edit its metadata, and delete a template. Deleting a template in use by a server SHALL be refused unless forced. Deleting a template SHALL remove its image and aliases from each node, and deleting an ISO SHALL remove its volume from each node; a node that cannot be reached or does not serve media SHALL NOT prevent the deletion from completing. Template downloads SHALL run as tasks and report progress. A template SHALL record its virtualization kind and filename, and duplicate filenames SHALL be refused.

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

#### Scenario: Delete removes the node image
- **WHEN** an administrator deletes a template that was downloaded to a node
- **THEN** the node's image and its alias are removed, and a template with the same name can be added again

#### Scenario: Delete survives an unreachable node
- **WHEN** an administrator deletes a template while a node is unreachable
- **THEN** the template is removed from the panel
