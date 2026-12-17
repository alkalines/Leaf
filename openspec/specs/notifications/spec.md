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
