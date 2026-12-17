# Spec Delta

## MODIFIED Requirements

### Requirement: Server record
Every server SHALL have a unique id, an owner (a user or an organization), a hosting node, a name, a kind (VM, container, or game), a resource spec of CPU cores, memory and disk, an image, and provider-specific extras. A resource spec with a non-positive value SHALL be rejected.

#### Scenario: Valid record accepted
- **WHEN** a server is created with a positive resource spec
- **THEN** the record carries owner, node, name, kind, resources, image, and extras

#### Scenario: Non-positive resource rejected
- **WHEN** a server is created with zero or negative CPU cores, memory, or disk
- **THEN** creating the record fails with a validation error

#### Scenario: Organization-owned server
- **WHEN** a server is created with an organization as its owner
- **THEN** the record carries that organization as its owner

### Requirement: Only the owner or an admin may act on a server
Reading, changing, powering, or deleting a server SHALL be allowed only to its owner (the owning user, or a member of the owning organization according to their role) or to an administrator. Any other user is refused.

#### Scenario: Owner reads their server
- **WHEN** the owner asks for their server
- **THEN** the server is returned

#### Scenario: Stranger refused
- **WHEN** a user who is neither the owner nor an administrator asks for the server
- **THEN** the request is refused as if the server did not exist

#### Scenario: Organization member allowed
- **WHEN** a member of the owning organization asks for the server
- **THEN** the server is returned

### Requirement: Server endpoints
`GET /servers` SHALL list the caller's servers (personal and those of organizations they belong to; administrators see all and may filter by owner or organization); create, read, update, and delete follow the resource conventions of the API, with creation and deletion returning 202 in the provisioning/deleting state.

#### Scenario: Owner sees only their servers
- **WHEN** two users each own a server and one lists servers
- **THEN** only that user's server appears

#### Scenario: Admin filters by organization
- **WHEN** an administrator lists servers filtered by an organization
- **THEN** only that organization's servers appear
