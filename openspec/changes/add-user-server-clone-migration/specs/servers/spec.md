# Spec Delta

## ADDED Requirements

### Requirement: Server lifecycle permissions
The server permission catalog SHALL include `settings.clone` and `settings.migrate` under the Settings area, grantable to subusers and enforced on clone and migration.

#### Scenario: Catalog lists clone and migration permissions
- **WHEN** the server permission catalog is fetched
- **THEN** `settings.clone` and `settings.migrate` appear under the Settings area

### Requirement: Effective server permissions endpoint
`GET /api/v1/servers/{id}/permissions` SHALL return the permission names the caller holds on that server, and an invisible server SHALL return 404.

#### Scenario: Owner reads effective permissions
- **WHEN** the owner requests the server's permissions
- **THEN** every server permission name is returned

#### Scenario: Organization member reads effective permissions
- **WHEN** a member of the owning organization requests the server's permissions
- **THEN** every server permission name is returned

#### Scenario: Subuser reads effective permissions
- **WHEN** a subuser requests the server's permissions
- **THEN** only their granted permission names are returned

#### Scenario: Administrator with server update reads effective permissions
- **WHEN** an administrator holding `server update` requests the server's permissions
- **THEN** every server permission name is returned

#### Scenario: Stranger cannot read permissions
- **WHEN** a user who is neither the owner, an organization member, an administrator, nor a subuser requests the server's permissions
- **THEN** the response is 404

### Requirement: Server settings clone and migration sections
Server Settings SHALL show a Clone section when the caller holds `settings.clone` and a Migration section when the caller holds `settings.migrate` for virtual machines and containers. A caller without the permission SHALL NOT see the section or trigger a clone or migration request from it.

#### Scenario: Owner sees clone and migration on a virtual machine
- **WHEN** the owner opens Server settings for a virtual machine
- **THEN** Clone and Migration appear as stacked sections without tabs

#### Scenario: Administrator sees clone and migration
- **WHEN** an administrator holding `server update` opens Server settings
- **THEN** Clone and Migration appear alongside the administrator sections

#### Scenario: Subuser with clone permission sees only clone
- **WHEN** a subuser holding `settings.clone` opens Server settings
- **THEN** Clone appears and Migration does not appear

#### Scenario: Subuser with migration permission sees only migration
- **WHEN** a subuser holding `settings.migrate` opens Server settings
- **THEN** Migration appears and Clone does not appear

#### Scenario: Subuser without clone or migration permission sees neither
- **WHEN** a subuser holding neither `settings.clone` nor `settings.migrate` opens Server settings
- **THEN** neither Clone nor Migration appears and no clone or migration request is sent

#### Scenario: Container settings follow permissions
- **WHEN** the owner opens Server settings for a container
- **THEN** Clone and Migration appear as stacked sections without tabs

## MODIFIED Requirements

### Requirement: Only the owner or an admin may act on a server
Reading, changing, powering, or deleting a server SHALL be allowed only to its owner (the owning user, or a member of the owning organization according to their role), an administrator holding the required administrative permission, or a subuser holding the server permission for that action. Any other user is refused.

#### Scenario: Owner reads their server
- **WHEN** the owner asks for their server
- **THEN** the server is returned

#### Scenario: Stranger refused
- **WHEN** a user who is neither the owner nor an administrator asks for the server
- **THEN** the request is refused as if the server did not exist

#### Scenario: Organization member allowed
- **WHEN** a member of the owning organization asks for the server
- **THEN** the server is returned

#### Scenario: Subuser acts within permission
- **WHEN** a subuser holding `settings.clone` clones the server
- **THEN** the action is accepted

#### Scenario: Subuser refused without permission
- **WHEN** a subuser without `settings.migrate` calls the migration endpoint
- **THEN** the response is 403
