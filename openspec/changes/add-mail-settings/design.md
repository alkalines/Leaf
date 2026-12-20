# Design

## Context:

See `proposal.md` for motivation. Today `domain_platform::EmailSettings` stores a `MailTransport` of `Smtp` or `Local` with host, port, username, encrypted password ciphertext, and from address, but no sender display name and no explicit encryption choice; `GET /api/v1/email/settings` and `PUT /api/v1/email/settings` in `http-platform` apply `mail.*` environment overrides, reject locked fields, encrypt the password through `AppState::cipher`, and audit through `AdminSettingsUpdated` with the password key marked secret; `POST /api/v1/email/test` sends a test message through `test_email_transport` without accepting a recipient. `domain_platform::EmailTemplate` and `EmailTemplateKind` cover nineteen system message kinds seeded once by `app-platform`, edited and reset through `PATCH /api/v1/email/templates/{id}` and `POST /api/v1/email/templates/{id}/reset`, and rendered through `TemplateMailer` in `app-notifications`, `app-operations`, `app-servers`, and `app-networking`. Notification toggles are `mail_notifications.*` keys in `domain_settings::PanelSettings`, including a global `enabled` switch and per-event flags with all-enabled defaults, read by `PanelNotificationSettings` and exposed through the panel settings API and page. Outgoing mail has no delivery records, and the admin interface split is creating a Mail page whose outgoing transport is a to-be-constructed placeholder while toggles and templates stay configurable. The active `add-server-notifications` change introduces unified notification channels, delivery records, and retries that reuse the mail transport and templates, and the active `minimal-interface` change owns the Mail page split and placeholder.

## Goals / Non-Goals:

**Goals:**

- One Mail capability and one Mail settings surface that owns outgoing transport, sender identity, notification toggles, templates, delivery failures, locks, permissions, and audit.
- Complete SMTP and SMTPS transport configuration with validated fields, encrypted passwords that never leave the server, and a test mail that reports the real outcome.
- Mail notification toggles and templates managed from Mail settings without breaking stored keys, defaults, environment overrides, or existing templates.
- Delivery failures visible and retryable where safe, with no credentials, tokens, or bodies retained, and no failure leaking into the triggering action.

**Non-Goals:**

- Billing mail, marketing campaigns, mailing lists, or a full mail transfer agent.
- Inbound mail handling, bounce mailbox ingestion, or provider-specific APIs such as SES or Postmark.
- Reworking notification channel subscriptions, per-server preferences, or webhook delivery, which belong to `add-server-notifications`.
- HTML template editing, localization of templates, or per-user template overrides.

## Decisions:

### One mail capability and extended existing routes

Add the `mail` capability as the single home for mail behavior and extend the existing `/api/v1/email/*` routes in `http-platform` instead of creating parallel routes: `GET` and `PUT /api/v1/email/settings` carry transport, encryption, sender address, and sender name; `POST /api/v1/email/test` accepts a recipient address; `GET` and `PUT /api/v1/email/notifications` manage the global switch and per-event toggles; the existing template routes keep their paths and gain variable metadata and validation; `GET /api/v1/email/deliveries` lists delivery records and `POST /api/v1/email/deliveries/{id}/retry` retries a failed notification delivery. Keeping the existing paths and crates (`domain-platform`, `app-platform`, `http-platform`) avoids a new crate for a small panel surface and keeps generated client churn limited to added fields and routes. The alternative of introducing `domain-mail` and `http-mail` crates was rejected because mail configuration is panel platform configuration already owned by `domain-platform`, and the alternative of moving to `/api/v1/mail/*` was rejected because it would break existing clients for no behavioral gain.

### Transport model

Extend `MailTransport` with `Smtps` and add a `MailEncryption` value object with `none`, `starttls`, and `tls`. SMTP accepts `none` or `starttls`; SMTPS accepts only `tls`; local sendmail requires no host, port, encryption, username, or password. `EmailSettings` gains `encryption` and `from_name`, validates a non-blank host, a nonzero port, a valid sender address through the users `Email` value object, and transport-compatible encryption, and keeps the password as ciphertext set through the existing cipher port. The API view reports `has_password` and never returns the ciphertext or plaintext; a blank password on save preserves the stored ciphertext and an explicit clear flag removes it. Selecting a transport defaults the port to 25 for SMTP without encryption, 587 for SMTP with STARTTLS, and 465 for SMTPS when the caller omits a port. Environment overrides extend the existing `mail.*` key family with `mail.encryption` and `mail.from_name`, and lock detection reports every overridden `mail.*` key. The alternative of storing encryption as a free-form string was rejected because it allows invalid transport and encryption pairs.

### Sender identity applied at the mail port

The sender address and display name are part of `EmailSettings` and are applied where outgoing messages are built so every panel mail, including notices, account mail, authentication mail, templates, and test mail, carries the configured From header. `from_address` remains validated and required; `from_name` is optional and omitted from the header when blank. The alternative of per-feature sender overrides was rejected because installations need one verifiable sender identity for SPF, DKIM, and DMARC alignment.

### Test mail uses effective settings and never persists

`POST /api/v1/email/test` accepts a recipient address, validates it, and sends a test message through the effective saved settings including environment overrides; it does not accept unsaved transport fields, so what is tested is what real mail uses. The response reports success or the transport error summary without credentials, the saved settings are never modified, and demo mode, a read-only configuration source, and callers without `email update` are refused with `403`. The transport adapter maps connection, TLS, authentication, and recipient errors into bounded summaries. The alternative of testing unsaved form values was rejected because a passing test would not guarantee the stored configuration works.

### Notification toggles keep their stored keys

The global switch and per-event toggles stay stored as the existing `mail_notifications.*` panel setting keys with their existing all-enabled defaults so environment overrides, existing installations, and `PanelNotificationSettings` keep working; only their management moves from the panel settings API and page to `/api/v1/email/notifications` and the Mail screen. The Mail API validates and audits toggle updates and reports environment-locked keys the same way mail settings do. The alternative of a new table and new keys was rejected because it would require migrating every installation and duplicate environment override handling.

### Templates gain variable metadata and validation

The closed `EmailTemplateKind` catalog stays the single template list; each kind gains a documented variable list in the domain, the template API returns that list per template, and saving a template rejects placeholders outside the list with `422`. Rendering continues through `TemplateMailer` with the same variable maps, editing applies to subsequent messages, resetting restores the stored default, and seeding remains idempotent so edits are never overwritten. Template updates and resets write audit entries naming the template kind. The alternative of free-form placeholders was rejected because a typo would silently render an empty value in production mail.

### Delivery records at the mail transport port

Every outgoing mail attempt is recorded by a decorator around the mail port, so notification mail, notices, account mail, authentication mail, and test mail all produce delivery records without each caller remembering to record. A record stores recipient address, template kind or subject, sender address, transport host, attempt number, outcome, bounded error summary, and timestamp; it never stores message bodies, verification links, password-reset tokens, two-factor codes, or credentials. Failures are logged with structured fields for transport host, recipient, and error summary and are swallowed after recording so the triggering action completes. Failed notification deliveries can be retried by an administrator with `email update`; retries re-render from the stored template kind and variables for non-authentication notification events and record a new attempt, while authentication mail failures are recorded without retry because the recipient requests a fresh message. Background work prunes records older than 30 days. When `add-server-notifications` is present, its unified notification delivery rows reference the mail delivery attempt instead of duplicating recipient and error fields; the transport-level record remains authoritative for every mail path. The alternative of recording only inside the notification service was rejected because password reset, verification, notices, and admin mail would remain invisible.

### Permissions and audit reuse existing vocabulary

Mail reads require `email view` or `email list`; mutations, test mail, and delivery retry require `email update`. The actor always comes from the verified session through `Actor`, and missing permission returns `403`. Settings saves, toggle saves, template edits and resets, and test sends write audit entries through the existing audit sink; the password key is marked secret and its old and new values are redacted, and the environment-supplied password is never returned. The alternative of adding new mail permissions was rejected because `email view`, `email list`, and `email update` already gate the existing mail and template routes and admin roles already assign them.

### Admin Mail screen

The admin Mail screen lives at `/admin/mail` in the Settings category, gated by `email view` or `email list`, and uses the shared `ResourceTable`, side sheet, confirmation dialog, and form primitives without page-level tabs. It renders four stacked sections: Outgoing mail with transport, host, port, encryption, username, masked password, sender address, sender name, environment-locked read-only fields, Save, and Test mail with a recipient field and outcome feedback; Notification toggles with the global switch and per-event toggles; Email templates as a `ResourceTable` with edit and reset actions, a side sheet listing supported variables, and reset confirmation; and Delivery failures listing recorded attempts with outcome, error summary, and retry on failed notification deliveries. Callers without `email update` see the sections without mutation controls, and the to-be-constructed placeholder for outgoing transport is removed. The Panel Settings screen drops its email group because the Mail screen owns it. The implementation reconciles the Settings category section list with the active `minimal-interface` change in the same session instead of shipping two navigation definitions.

## Risks / Trade-offs:

- [Environment overrides for new `mail.encryption` and `mail.from_name` keys drift from lock reporting] → derive override application, validation, and locked-field reporting from one key table and test each key.
- [SMTPS and STARTTLS behavior differs across providers] → test connection, TLS, and authentication errors through the transport adapter with a fake server, and keep test mail reporting bounded error summaries without credentials.
- [Delivery records retain recipient addresses and subjects] → never store bodies, tokens, or credentials, restrict reads to `email view` and `email list`, and prune records after 30 days.
- [Retrying notification deliveries can duplicate mail after a worker crash] → document at-least-once retry, record each attempt, and make retry an explicit administrator action.
- [Overlap with `add-server-notifications` delivery records] → keep one transport-level delivery record and reference it from notification deliveries; coordinate the schema with that change before merging migrations.
- [Overlap with the active `minimal-interface` Mail page split] → treat the split as the baseline, remove only the outgoing transport placeholder, and update the Settings navigation list and admin-console docs in the same session.
- [Password handling regressions] → test that responses never contain the password or ciphertext, blank saves preserve the stored value, explicit clear removes it, and audit records redact old and new values.

## Migration Plan:

1. Extend `EmailSettings` and `MailTransport` with encryption, SMTPS, and sender name, map existing stored rows with defaults derived from transport and port, and extend the `mail.*` override key table.
2. Add template variable metadata and validation while keeping existing templates, seeding, and reset behavior.
3. Move toggle management to the mail notification API over the existing `mail_notifications.*` keys and remove the email group and mail test from the panel settings API and page.
4. Add the transport-level delivery record table, recording decorator, failure logging, retry endpoint, and retention pruning; link unified notification deliveries when `add-server-notifications` is present.
5. Build the `/admin/mail` screen replacing the placeholder, remove the Panel Settings email group, regenerate the OpenAPI client, and update docs and E2E navigation.
6. Rollback before the delivery table is populated restores the previous settings endpoints and Panel Settings email group while keeping stored mail settings, toggles, and templates intact.
