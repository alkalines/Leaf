# Spec Delta

## MODIFIED Requirements

### Requirement: Notification events
The panel SHALL notify users about account creation, password changes, being added to or removed from a server, server installation completion, server reinstall completion, backup completion for manual and scheduled backups, and backup restore completion or failure. Account events SHALL use email; server events SHALL be delivered through the server notification channels and email, respecting installation mail settings and per-user preferences.

#### Scenario: Account created notification
- **WHEN** an account is created for a user
- **THEN** a notification is delivered according to the configured channel

#### Scenario: Added to server notified
- **WHEN** a user is added as a subuser of a server
- **THEN** that user receives a notification naming the server

#### Scenario: Removed from server notified
- **WHEN** a subuser is removed from a server
- **THEN** that user receives a notification naming the server

#### Scenario: Install completed notified
- **WHEN** a server's first install completes
- **THEN** the server owner receives a notification

#### Scenario: Reinstall completed notified
- **WHEN** a server is reinstalled
- **THEN** the server owner receives a notification

#### Scenario: Backup completed notified
- **WHEN** a manual backup completes and manual backup notifications are enabled for the owner
- **THEN** the owner receives a notification naming the backup

#### Scenario: Scheduled backup completion respects preference
- **WHEN** a scheduled backup completes and the owner has scheduled backup notifications enabled
- **THEN** the owner receives a notification and users with the preference disabled do not

#### Scenario: Restore completed notified
- **WHEN** a backup restore completes
- **THEN** the server owner receives a notification

#### Scenario: Restore failed notified
- **WHEN** a backup restore fails
- **THEN** the server owner receives a notification naming the failure

#### Scenario: Server event reaches subscribed channel
- **WHEN** a server install completes and a server webhook channel subscribes to install completion
- **THEN** the channel receives the event and the owner receives email when enabled

### Requirement: Per-server notification preferences
A user SHALL choose, per server and per notification event, whether to receive email notifications for server events. Manual and scheduled backup completion preferences SHALL default to disabled; other server events SHALL default to the installation mail setting. Preferences SHALL apply only to that user and server.

#### Scenario: Disable manual backup notifications
- **WHEN** a user disables manual backup notifications for a server
- **THEN** manual backup completions for that server do not notify them while other servers still do

#### Scenario: Preference is per user
- **WHEN** one user disables scheduled backup notifications
- **THEN** other users' preferences for the same server are unchanged

#### Scenario: Enable install completion email
- **WHEN** a user enables install completion email notifications for a server
- **THEN** install completions for that server notify them and other users are unchanged

#### Scenario: Preference is per server
- **WHEN** a user disables install completion email notifications for one server
- **THEN** install completions for another server still notify them

### Requirement: Notification delivery respects configuration
Notifications SHALL use the configured mail settings and server notification channels, and email SHALL be skipped when mail is disabled or the recipient has no verified address. Every delivery attempt SHALL be recorded. Notification delivery failures SHALL be logged and recorded and SHALL NOT fail the triggering action.

#### Scenario: Mail disabled skips email
- **WHEN** mail is disabled and an account is created
- **THEN** no email is sent and the account creation still succeeds

#### Scenario: Delivery failure does not fail action
- **WHEN** the mail server rejects a notification
- **THEN** the failure is logged and recorded and the triggering action completes

#### Scenario: Delivery attempt recorded
- **WHEN** a notification is delivered by email
- **THEN** a delivery record stores the event, recipient, attempt, and outcome
