# Notifications Specification

## Purpose

Messages the panel sends to users and administrators, and their templates.

## Requirements

### Requirement: Mail to user and notices
An administrator SHALL send a message to one or all users and SHALL create, edit, and delete notices shown to users in the panel. A notice SHALL carry a title and content and SHALL be addressed to selected users or to all users.

#### Scenario: Mail sent
- **WHEN** an administrator mails a user
- **THEN** the message is delivered and the delivery is recorded

#### Scenario: Notice shown
- **WHEN** a notice is active
- **THEN** it appears to the addressed users

#### Scenario: Notice deleted
- **WHEN** an administrator deletes a notice
- **THEN** it no longer appears to users

### Requirement: Email settings
An administrator SHALL configure the outgoing mail transport (SMTP or local), including the sender address and SMTP server settings. The configuration SHALL be validated by a test message and SHALL store credentials encrypted.

#### Scenario: SMTP configured
- **WHEN** an administrator saves SMTP settings
- **THEN** a test message succeeds and subsequent mail uses it

#### Scenario: Test failure reported
- **WHEN** the transport test fails
- **THEN** the error is reported and the settings remain editable

### Requirement: Email templates
The panel SHALL provide editable templates for system messages (server created, suspended, unsuspended, bandwidth overuse, auto-suspend warning, auto-suspended, backup result, task failure, password reset, two-factor code). Each template SHALL support variables documented per template and SHALL render the message from them. A template SHALL be resettable to its default.

#### Scenario: Template edited
- **WHEN** an administrator edits the auto-suspend warning template
- **THEN** later warnings render with the edited text and variables filled

#### Scenario: Variables filled
- **WHEN** a bandwidth overuse notice is sent
- **THEN** the template's hostname, IP, and usage variables are filled in

#### Scenario: Template reset
- **WHEN** an administrator resets a template
- **THEN** the default template text is restored

### Requirement: Notification events
The panel SHALL notify users about account creation, being added to or removed from a server, server installation completion, server reinstall completion, backup completion for manual and scheduled backups, and backup restore completion or failure. Each event SHALL be individually enabled or disabled by installation mail settings.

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

### Requirement: Per-server notification preferences
A user SHALL choose, per server, whether to receive manual backup notifications and scheduled backup notifications. Both preferences SHALL default to disabled and SHALL apply only to that user and server.

#### Scenario: Disable manual backup notifications
- **WHEN** a user disables manual backup notifications for a server
- **THEN** manual backup completions for that server do not notify them while other servers still do

#### Scenario: Preference is per user
- **WHEN** one user disables scheduled backup notifications
- **THEN** other users' preferences for the same server are unchanged

### Requirement: Notification delivery respects configuration
Notifications SHALL use the configured mail settings and SHALL be skipped when mail is disabled or the recipient has no verified address. Notification delivery failures SHALL be logged and SHALL NOT fail the triggering action.

#### Scenario: Mail disabled skips email
- **WHEN** mail is disabled and an account is created
- **THEN** no email is sent and the account creation still succeeds

#### Scenario: Delivery failure does not fail action
- **WHEN** the mail server rejects a notification
- **THEN** the failure is logged and the triggering action completes
