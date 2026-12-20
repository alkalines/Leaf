# Proposal

## Why:

Mail configuration is split across three surfaces and only partially wired: outgoing transport settings live in the email settings endpoints, notification toggles live in panel runtime settings, and email templates live behind a separate templates list, with no sender display name, no SMTPS or explicit encryption choice, no delivery failure records, and no single place that shows which mail behavior an installation actually has. The admin interface split gives Mail its own page and leaves the outgoing transport as a to-be-constructed placeholder while notification toggles and templates stay configurable. This change defines the full future Mail capability so that placeholder becomes a complete, audited, permission-gated mail configuration and delivery surface.

## What Changes:

- **Outgoing mail transport:** an administrator configures SMTP, SMTPS, or local sendmail with host, port, encryption mode (none, STARTTLS, or implicit TLS), optional username, password stored encrypted and never returned, and sender address and display name; invalid settings are rejected and a blank password keeps the stored one.
- **Sender identity:** every outgoing panel message uses the configured sender address and display name, and a missing or malformed sender address is rejected.
- **Transport validation and test mail:** saving validates transport fields, and a test mail action sends through the effective saved settings to a supplied recipient and reports success or the transport error without changing saved settings or exposing credentials.
- **Mail notification event toggles:** the global mail notification switch and per-event installation toggles (account created, subuser added, subuser removed, install completed, reinstall completed, backup completed, restore completed, restore failed) move from panel runtime settings to Mail settings with their stored keys and defaults preserved.
- **Email templates:** the closed set of system message templates is managed from Mail settings with subject and body editing, the supported variables documented per template, unknown variables rejected, and reset to default; defaults seed once without overwriting edits.
- **Delivery failure handling and audit:** every outgoing mail attempt is recorded with recipient, template kind or subject, sender, transport host, outcome, error summary, and timestamp; failures are logged and never fail the triggering action, credentials and message bodies are never recorded, administrators review delivery records and retry failed notification deliveries, and settings, toggles, template edits, resets, and test sends write audit entries with secrets redacted.
- **Environment locks:** mail transport fields, notification toggles, and templates respect the lock rules; process-environment values override stored values and show read-only, and demo mode or a read-only configuration source refuses saves and test mail.
- **Permissions:** reading mail settings, notification toggles, templates, and delivery records requires `email view` or `email list`; changing them, sending test mail, and retrying deliveries require `email update`; callers without permission receive `403`.
- **Admin Mail screen:** the Mail page at `/admin/mail` in the Settings category replaces the to-be-constructed outgoing transport placeholder with stacked Outgoing mail, Notification toggles, Email templates, and Delivery failures sections without page-level tabs, using the shared interface primitives and permission gating.

## Capabilities

### New Capabilities

- `mail`: outgoing mail transport configuration, sender identity, transport validation and test mail, mail notification event toggles, email template management with variables and reset, delivery failure handling and audit, environment locks, and mail permissions.

### Modified Capabilities

- `notifications`: the Email settings and Email templates requirements move to the `mail` capability while notification delivery keeps using the configured mail transport, toggles, and templates.
- `panel-settings`: mail is no longer a panel runtime settings group, mail test moves to the Mail capability, and mail notification toggles leave the operational and operations settings lists.
- `admin-console`: the administration Settings category gains a Mail screen that replaces the to-be-constructed outgoing transport placeholder and exposes outgoing mail, notification toggles, email templates, and delivery failures.

## Impact

Backend crates `domain-platform`, `domain-settings`, `domain-notifications`, `app-platform`, `app-settings`, `app-notifications`, `http-platform`, `http-settings`, `infra/persistence`, `infra/db-entities`, `infra/db-migration`, `infra/jobs`, the `kernel` mail adapter, and the `api` and `worker` binaries; frontend admin Mail route, Panel Settings removal of the email section, generated API client, shared interface primitives, and affected backend, frontend, and E2E tests; affected OpenSpec specs and agent docs for mail. No billing work, no new external services, and no change to the panel-to-agent transport. The active `minimal-interface` change owns the Mail page split and placeholder, and `add-server-notifications` owns unified notification delivery records and retries; implementation reconciles the Settings navigation list and delivery record model with both changes in the same session.
