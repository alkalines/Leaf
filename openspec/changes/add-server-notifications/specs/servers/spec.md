# Spec Delta

## MODIFIED Requirements

### Requirement: Server detail interface covers the new operations
The server detail SHALL offer routed sidebar pages for console, monitoring, activity, files, network, access control, schedules, databases, startup, backups, volumes and disks, settings, rescue, and admin-only transfers. Notification channels, delivery history, and per-user preferences SHALL be managed in a Notifications card on Server settings. Controls and pages the caller lacks permission for SHALL be hidden, and server-side refusals SHALL appear as errors.

#### Scenario: Owner sees file browser
- **WHEN** the owner opens the files page
- **THEN** the current directory lists with actions for the owner's permissions

#### Scenario: Subuser sees limited controls
- **WHEN** a subuser without backup permission opens the server
- **THEN** the backups page link is absent

#### Scenario: Server pages are routes
- **WHEN** the owner opens files, schedules, databases, startup, volumes and disks, network, or transfers
- **THEN** each opens at its own server route without a tab bar

#### Scenario: Notifications live in Server settings
- **WHEN** the owner opens Server settings
- **THEN** a Notifications card lists the server's channels, delivery history, and email preferences, and the sidebar offers no Notifications or Webhooks page
