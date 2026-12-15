# Spec Delta

## Purpose

Messages the panel sends to users and administrators, and their templates.

## ADDED Requirements

### Requirement: Mail to user and notices
An administrator SHALL send a message to one or all users and SHALL create, edit, and delete notices shown to users in the panel.

#### Scenario: Mail sent
- **WHEN** an administrator mails a user
- **THEN** the message is delivered and the delivery is recorded

#### Scenario: Notice shown
- **WHEN** a notice is active
- **THEN** it appears to the addressed users

### Requirement: Email settings
An administrator SHALL configure the outgoing mail transport (SMTP or local). The configuration SHALL be validated by a test message and SHALL store credentials encrypted.

#### Scenario: SMTP configured
- **WHEN** an administrator saves SMTP settings
- **THEN** a test message succeeds and subsequent mail uses it

#### Scenario: Test failure reported
- **WHEN** the transport test fails
- **THEN** the error is reported and the settings remain editable

### Requirement: Email templates
The panel SHALL provide editable templates for system messages (server created, suspended, unsuspended, bandwidth overuse, auto-suspend warning, auto-suspended, backup result, task failure). Each template SHALL support variables documented per template and SHALL render the message from them.

#### Scenario: Template edited
- **WHEN** an administrator edits the auto-suspend warning template
- **THEN** later warnings render with the edited text and variables filled

#### Scenario: Variables filled
- **WHEN** a bandwidth overuse notice is sent
- **THEN** the template's hostname, IP, and usage variables are filled in
