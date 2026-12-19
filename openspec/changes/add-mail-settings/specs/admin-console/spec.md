# Spec Delta

## ADDED Requirements

### Requirement: Mail screen

The administration Settings category SHALL include a Mail screen at `/admin/mail` that replaces the to-be-constructed outgoing transport placeholder. The screen SHALL show stacked Outgoing mail, Notification toggles, Email templates, and Delivery failures sections without page-level tabs, gated by `email view` or `email list` for viewing and `email update` for changes.

#### Scenario: Placeholder replaced

- **WHEN** an administrator holding `email view` opens Mail
- **THEN** the outgoing mail controls render instead of a to-be-constructed empty state

#### Scenario: Non-permitted caller kept out

- **WHEN** a caller without `email view` and `email list` navigates to `/admin/mail`
- **THEN** the interface keeps them out of the route

#### Scenario: Mail has no tabs

- **WHEN** an administrator opens Mail
- **THEN** outgoing mail, notification toggles, email templates, and delivery failures are reachable without a tab bar

### Requirement: Mail screen outgoing mail controls

The Outgoing mail section SHALL configure transport, host, port, encryption, username, password, sender address, and sender name, render environment-locked fields read-only, mask the stored password, save settings, and send a test mail to a supplied recipient with outcome feedback. Notification toggles SHALL save the global switch and per-event toggles. Callers without `email update` SHALL see no save or test controls.

#### Scenario: Mail settings saved and tested

- **WHEN** an administrator with `email update` saves SMTP settings and sends a test mail
- **THEN** the settings persist and the test success or failure outcome is shown

#### Scenario: Locked fields read-only

- **WHEN** the process environment defines the mail host
- **THEN** the host field renders read-only with the environment value and saving a different host is refused

#### Scenario: Password masked

- **WHEN** a password is stored and the administrator opens Outgoing mail
- **THEN** the password field is masked and empty, and saving with it blank keeps the stored password

#### Scenario: Notification toggles saved

- **WHEN** an administrator disables an event toggle and saves
- **THEN** the toggle persists and subsequent events respect it

#### Scenario: Read-only caller sees no save controls

- **WHEN** an administrator holding `email view` without `email update` opens Mail
- **THEN** the mail settings and toggles render and save and test controls are not rendered

### Requirement: Mail screen templates and deliveries

The Email templates section SHALL list templates in a `ResourceTable` with edit and reset actions, a side sheet listing supported variables, and reset confirmation. The Delivery failures section SHALL list recorded attempts with outcome and error summary and offer retry for failed notification deliveries. Callers without `email update` SHALL see no edit, reset, or retry controls.

#### Scenario: Templates edited and reset

- **WHEN** an administrator edits a template and later resets it
- **THEN** the edited subject and body appear in the editor and reset restores the default after confirmation

#### Scenario: Template variables shown

- **WHEN** an administrator opens a template for editing
- **THEN** the variables the template supports are listed in the editor

#### Scenario: Delivery failures reviewed and retried

- **WHEN** an administrator opens Delivery failures and retries a failed notification delivery
- **THEN** a new attempt is recorded and the delivery list refreshes

#### Scenario: Read-only caller sees no template or retry controls

- **WHEN** an administrator holding `email view` without `email update` opens Mail
- **THEN** templates and delivery failures render and edit, reset, and retry controls are not rendered
