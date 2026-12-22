# Spec Delta

## MODIFIED Requirements

### Requirement: Image selection at creation
Creating a server SHALL require choosing an available template or image for the selected node and kind. A request naming an unknown or unavailable template SHALL be rejected with 422. The created server SHALL record the template it came from. The VM creation dialog SHALL require choosing an OS template and SHALL NOT send a fixed default image.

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

#### Scenario: VM creation asks for an operating system
- **WHEN** the user opens the VM creation dialog
- **THEN** an Operating system field is required, Create is disabled until one is chosen, and the request sends `template_id` without a fixed image
