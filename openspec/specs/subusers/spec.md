# subusers Specification

## Purpose

Accounts granted access to one server with an explicit set of permissions.

## Requirements

### Requirement: Subuser permissions
A subuser SHALL hold a subset of server permissions grouped by area: websocket connect, control, file, backup, schedule, user, database, allocation, activity, mount, startup, and settings. Every subuser SHALL include websocket connect.

#### Scenario: Permission enforced on action
- **WHEN** a subuser without control start asks to start the server
- **THEN** the request is refused with 403

#### Scenario: Catalog enumerates every permission
- **WHEN** the permission catalog is read
- **THEN** it includes `websocket.connect`, `control.console`, `control.start`, `control.stop`, `control.restart`, `file.read`, `file.read-content`, `file.create`, `file.update`, `file.delete`, `file.archive`, `file.sftp`, `backup.read`, `backup.create`, `backup.delete`, `backup.download`, `backup.restore`, `schedule.read`, `schedule.create`, `schedule.update`, `schedule.delete`, `user.read`, `user.create`, `user.update`, `user.delete`, `database.read`, `database.create`, `database.update`, `database.delete`, `database.view-password`, `allocation.read`, `allocation.create`, `allocation.update`, `allocation.delete`, `activity.read`, `mount.read`, `mount.update`, `startup.read`, `startup.update`, `startup.docker-image`, `settings.rename`, `settings.description`, `settings.reinstall`, and `settings.change-icon`

#### Scenario: Permission allows action
- **WHEN** a subuser with control restart asks to restart the server
- **THEN** the request is accepted

#### Scenario: Websocket permission always present
- **WHEN** a subuser is created with an empty permission list
- **THEN** the stored permissions include websocket connect

### Requirement: Permission catalog endpoint
The panel SHALL expose the catalog of server permissions grouped by area, so clients can render permission choices without hardcoding them.

#### Scenario: Catalog returned
- **WHEN** an authenticated user requests the permission catalog
- **THEN** every server permission appears grouped by area

### Requirement: Subuser management
A server owner or a user with subuser management permission SHALL add a subuser by email, list subusers, view one, change permissions, and remove one. Adding an unknown email SHALL create a regular account for it. The owner SHALL NOT be added as a subuser, duplicates SHALL be rejected, and a subuser SHALL NOT edit their own permissions.

#### Scenario: Add existing account
- **WHEN** the owner adds a registered user by email with file read permission
- **THEN** the user appears in the subuser list with that permission

#### Scenario: Unknown email creates account
- **WHEN** the owner adds an email that has no account
- **THEN** a regular account is created and added as a subuser

#### Scenario: Owner cannot be subuser
- **WHEN** the owner adds their own email
- **THEN** the request is rejected with 422

#### Scenario: Self-edit refused
- **WHEN** a subuser tries to change their own permissions
- **THEN** the response is 403

#### Scenario: Duplicate rejected
- **WHEN** the owner adds an existing subuser again
- **THEN** the request fails with 409

### Requirement: Subuser permissions cannot exceed the actor
A user managing subusers SHALL grant only permissions they themselves hold, except the owner and administrators with server update permission, who hold all permissions. Unknown permission names SHALL be discarded.

#### Scenario: Manager clamped
- **WHEN** a subuser with user management and file read adds a subuser with backup create
- **THEN** backup create is not stored

#### Scenario: Owner grants anything
- **WHEN** the owner adds a subuser with every permission
- **THEN** all valid permissions are stored

### Requirement: Subuser changes revoke access
Changing or removing a subuser SHALL revoke their active file transfer sessions on the server's node and SHALL log the change.

#### Scenario: Removal revokes session
- **WHEN** the owner removes a subuser
- **THEN** the subuser's active SFTP sessions for the server are revoked

#### Scenario: Change logged
- **WHEN** the owner changes a subuser's permissions
- **THEN** an activity record records the new permission set
