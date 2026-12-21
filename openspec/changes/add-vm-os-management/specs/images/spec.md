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

#### Scenario: VM creation asks for an operating system
- **WHEN** the user opens the VM creation dialog
- **THEN** an Operating system field is required, Create is disabled until one is chosen, and the request sends `template_id` without a fixed image
