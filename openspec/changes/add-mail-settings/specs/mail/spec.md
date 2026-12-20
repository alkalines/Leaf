# Spec Delta

## ADDED Requirements

### Requirement: Outgoing mail transport

An administrator SHALL configure the outgoing mail transport as SMTP, SMTPS, or local sendmail. SMTP and SMTPS SHALL carry a host, port, encryption mode, optional username, optional password, sender address, and display name; local sendmail SHALL require only sender address and display name. SMTP SHALL accept no encryption or STARTTLS and SMTPS SHALL use implicit TLS. Invalid settings SHALL fail with 422 and leave saved settings unchanged.

#### Scenario: SMTP configured

- **WHEN** an administrator saves SMTP settings with a host, port, STARTTLS, username, password, and sender address
- **THEN** the settings are stored and subsequent mail uses that transport and host

#### Scenario: SMTPS configured

- **WHEN** an administrator selects SMTPS with implicit TLS and omits the port
- **THEN** the transport uses implicit TLS and the port defaults to 465

#### Scenario: SMTP port defaults

- **WHEN** an administrator selects SMTP with STARTTLS or no encryption and omits the port
- **THEN** the port defaults to 587 for STARTTLS and 25 for no encryption

#### Scenario: Invalid settings rejected

- **WHEN** an administrator saves a blank host, port 0, a malformed sender address, or SMTP with implicit TLS
- **THEN** the response is 422 and the saved settings are unchanged

#### Scenario: Local sendmail configured

- **WHEN** an administrator selects local sendmail with a sender address
- **THEN** the settings save without a host, port, or encryption and mail is sent through the local sendmail binary

### Requirement: Mail password storage

A mail password SHALL be stored encrypted and SHALL never be returned in any response. Saving with a blank password SHALL keep the stored password, and an explicit clear SHALL remove it.

#### Scenario: Password never returned

- **WHEN** an administrator reads mail settings after saving a password
- **THEN** the response reports that a password is stored without returning the password or its ciphertext

#### Scenario: Blank password keeps stored password

- **WHEN** an administrator saves mail settings with an empty password field
- **THEN** the previously stored password remains in effect

#### Scenario: Password cleared explicitly

- **WHEN** an administrator explicitly clears the password
- **THEN** no password is stored and mail is sent without authentication

### Requirement: Sender identity

Every outgoing panel message SHALL use the configured sender address and display name as its sender. The sender address SHALL be a valid email address and SHALL be required, and a blank or malformed sender address SHALL be rejected with 422. Changing sender identity SHALL apply to subsequent mail.

#### Scenario: Sender name applied

- **WHEN** an administrator sets a sender address and display name
- **THEN** subsequent outgoing mail carries that address and display name as its sender

#### Scenario: Invalid sender rejected

- **WHEN** an administrator saves a blank or malformed sender address
- **THEN** the response is 422 and the saved sender identity is unchanged

#### Scenario: Sender change applies to subsequent mail

- **WHEN** an administrator changes the sender address or display name
- **THEN** mail sent after the change uses the new identity and previously delivered mail is unaffected

### Requirement: Transport validation and test mail

The panel SHALL validate transport fields when settings are saved. An administrator with mail update permission SHALL send a test mail to a supplied recipient through the effective saved settings and see the outcome. A test mail SHALL NOT modify saved settings or expose credentials, and SHALL be refused with 403 without mail update permission, in demo mode, or when configuration is read-only. A malformed recipient SHALL fail with 422.

#### Scenario: Test mail succeeds

- **WHEN** an administrator sends a test mail to a valid recipient through working transport settings
- **THEN** the panel sends the test message and reports success

#### Scenario: Test mail fails

- **WHEN** the mail transport rejects the test message
- **THEN** the panel reports the failure summary without changing the saved settings

#### Scenario: Test mail uses environment overrides

- **WHEN** the process environment defines the mail host and an administrator sends a test mail
- **THEN** the test uses the environment host rather than the stored host

#### Scenario: Invalid test recipient rejected

- **WHEN** an administrator sends a test mail to a malformed recipient address
- **THEN** the response is 422 and no test message is sent

#### Scenario: Test mail refused in demo mode

- **WHEN** the panel runs in demo mode and an administrator sends a test mail
- **THEN** the response is 403 and no test message is sent

#### Scenario: Test mail requires permission

- **WHEN** a caller without mail update permission sends a test mail
- **THEN** the response is 403 and no test message is sent

### Requirement: Mail notification event toggles

The panel SHALL provide a global mail notification switch and an individual toggle for each mail notification event: account created, subuser added, subuser removed, install completed, reinstall completed, backup completed, restore completed, and restore failed. A disabled global switch SHALL suppress every event email, and a disabled event toggle SHALL suppress only that event's email. Toggles SHALL default to enabled, SHALL apply to subsequent events, and SHALL be independently controllable.

#### Scenario: Event toggle suppresses only that event

- **WHEN** the account-created toggle is disabled and the subuser-added toggle remains enabled
- **THEN** creating an account sends no email and adding a subuser still sends email

#### Scenario: Global switch suppresses all event mail

- **WHEN** the global mail notification switch is disabled
- **THEN** no notification event sends email while per-event toggle values are preserved

#### Scenario: Toggles default to enabled

- **WHEN** a fresh installation reads mail notification toggles
- **THEN** the global switch and every event toggle report enabled

#### Scenario: Toggle change applies to subsequent events

- **WHEN** an administrator disables the install-completed toggle
- **THEN** install completions after the change send no email and earlier deliveries are unaffected

#### Scenario: Per-user preference still applies

- **WHEN** the backup-completed toggle is enabled and a user has disabled backup notifications for a server
- **THEN** that user receives no backup email for that server

### Requirement: Email templates

The panel SHALL provide one editable template per system message kind, each with a subject and body, documented supported variables, and rendering with those variables filled in. Editing SHALL apply to subsequent messages, resetting SHALL restore the default subject and body, and saving an unknown variable SHALL fail with 422. Defaults SHALL seed once without overwriting edits.

#### Scenario: System template kinds

- **WHEN** an administrator lists email templates
- **THEN** server created, server suspended, server unsuspended, bandwidth overuse, auto-suspend warning, auto-suspended, backup result, task failure, password reset, two-factor code, account created, password changed, subuser added, subuser removed, install completed, reinstall completed, restore completed, restore failed, and email verification templates appear

#### Scenario: Template edited

- **WHEN** an administrator edits the auto-suspend warning template
- **THEN** later warnings render with the edited subject and body and variables filled

#### Scenario: Variables filled

- **WHEN** a bandwidth overuse notice is sent
- **THEN** the template's hostname, IP, and usage variables are filled in

#### Scenario: Unknown variable rejected

- **WHEN** an administrator saves a template containing a variable the template does not support
- **THEN** the response is 422 and the saved template is unchanged

#### Scenario: Supported variables documented

- **WHEN** an administrator opens a template for editing
- **THEN** the variables the template supports are listed

#### Scenario: Template reset

- **WHEN** an administrator resets a template
- **THEN** the default subject and body are restored

#### Scenario: Defaults seed once

- **WHEN** templates are loaded after an administrator has edited one
- **THEN** the edited template is preserved and missing default templates are seeded

### Requirement: Delivery failure handling and records

The panel SHALL record every outgoing mail attempt with recipient, template kind or subject, sender, transport host, attempt outcome, error summary when failed, and timestamp, without recording bodies, tokens, codes, or credentials. Failed deliveries SHALL be logged without failing the triggering action. Administrators SHALL review records, failed non-authentication notification deliveries SHALL be retryable with mail update permission, and records SHALL be pruned after 30 days.

#### Scenario: Failed delivery recorded

- **WHEN** the mail transport rejects an outgoing message
- **THEN** a delivery record stores the recipient, subject or template kind, sender, transport host, failed outcome, error summary, and timestamp

#### Scenario: Delivery failure does not fail action

- **WHEN** the mail server rejects a notification email
- **THEN** the failure is logged and recorded and the triggering action completes

#### Scenario: Failed notification delivery retried

- **WHEN** an administrator retries a failed notification delivery
- **THEN** the message is sent again and a new delivery attempt is recorded

#### Scenario: Authentication mail not retryable

- **WHEN** a password reset or verification email fails
- **THEN** the failure is recorded and no retry action is offered for it

#### Scenario: Sensitive content absent from records

- **WHEN** an administrator reviews delivery records
- **THEN** no message body, verification link, password-reset token, two-factor code, or credential appears in any record

#### Scenario: Old delivery records pruned

- **WHEN** delivery records are older than 30 days
- **THEN** background work removes them

### Requirement: Mail environment locks

A mail transport field, notification toggle, or template SHALL be read-only when the process environment defines it, when the configuration source is read-only, or in demo mode. Environment-defined values SHALL be shown read-only, used for effective sending, and refused on change with 403. Saves and test mail SHALL be refused with 403 in demo mode or with a read-only configuration source. Locked fields SHALL be reported.

#### Scenario: Environment mail host locked

- **WHEN** the process environment defines the mail host
- **THEN** the host field shows the environment value read-only and saving a different host is refused with 403

#### Scenario: Environment value used for sending

- **WHEN** the process environment defines the mail host and a message is sent
- **THEN** the message uses the environment host rather than the stored host

#### Scenario: Environment toggle locked

- **WHEN** the process environment defines a mail notification toggle
- **THEN** the toggle shows the environment value read-only and changing it is refused with 403

#### Scenario: Demo mode refuses mail changes

- **WHEN** the panel runs in demo mode and an administrator tries to save mail settings, save toggles, save a template, or send a test mail
- **THEN** the request is refused with 403

#### Scenario: Read-only configuration refuses changes

- **WHEN** the panel configuration source is read-only and an administrator tries to save mail settings
- **THEN** the request is refused with 403

#### Scenario: Locked fields reported

- **WHEN** an administrator reads mail settings with environment overrides present
- **THEN** the response lists the overridden fields as locked

### Requirement: Mail permissions

Reading mail settings, notification toggles, email templates, and delivery records SHALL require `email view` or `email list` permission. Changing mail settings, notification toggles, or templates and sending test mail or retrying a delivery SHALL require `email update` permission. Callers without the required permission SHALL receive 403, and the acting administrator SHALL be derived from the verified session.

#### Scenario: Read requires mail view permission

- **WHEN** a caller without `email view` and `email list` reads mail settings, toggles, templates, or delivery records
- **THEN** the response is 403

#### Scenario: Change requires mail update permission

- **WHEN** a caller holding `email view` without `email update` changes mail settings, toggles, or a template
- **THEN** the response is 403 and the stored values are unchanged

#### Scenario: Retry requires mail update permission

- **WHEN** a caller without `email update` retries a failed delivery
- **THEN** the response is 403 and no new attempt is recorded

#### Scenario: Session identity used

- **WHEN** an administrator changes mail settings
- **THEN** the audit record names the authenticated administrator from the session

### Requirement: Mail audit and secrets

Every change to mail settings, notification toggles, or email templates, every template reset, and every test mail SHALL produce an audit record naming the actor, the changed fields or template, and the outcome. Password values SHALL be redacted in audit records and SHALL never appear in logs or API responses, and an environment-supplied password SHALL not be exposed.

#### Scenario: Settings save audited

- **WHEN** an administrator saves changed mail settings
- **THEN** an audit record names the changed keys and the actor

#### Scenario: Password redacted in audit

- **WHEN** an administrator changes the mail password
- **THEN** the audit record names the password key without its old or new value

#### Scenario: Template change audited

- **WHEN** an administrator edits or resets an email template
- **THEN** an audit record names the template kind and the actor

#### Scenario: Test mail audited

- **WHEN** an administrator sends a test mail
- **THEN** an audit record names the actor, recipient, and outcome without credentials

#### Scenario: Toggle change audited

- **WHEN** an administrator changes a mail notification toggle
- **THEN** an audit record names the changed toggle and the actor
