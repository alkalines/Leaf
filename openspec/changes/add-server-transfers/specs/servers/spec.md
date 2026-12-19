# Spec Delta

## MODIFIED Requirements

### Requirement: Server detail interface covers the new operations
The server detail interface SHALL offer routed sidebar pages for console, monitoring, activity, files, network, access control, schedules, databases, startup, backups, volumes and disks, settings, rescue, and permission-gated transfers. Volumes and disks SHALL include mounts, and Server settings SHALL include the Notifications placeholder card for permitted administrators. Controls and pages the caller lacks permission for SHALL be hidden.

#### Scenario: Owner sees file browser
- **WHEN** the owner opens the files page
- **THEN** the current directory lists with actions for the owner's permissions

#### Scenario: Subuser sees limited controls
- **WHEN** a subuser without backup permission opens the server
- **THEN** the backups page link is absent

#### Scenario: Subuser with transfer permission opens Transfers
- **WHEN** a subuser holding `settings.transfer` opens the server
- **THEN** the Transfers page link is offered and its controls appear

#### Scenario: Server pages are routes
- **WHEN** the owner opens files, schedules, databases, startup, volumes and disks, network, settings, or transfers
- **THEN** each opens at its own server route without a tab bar
