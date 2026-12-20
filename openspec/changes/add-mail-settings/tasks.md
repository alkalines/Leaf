# Tasks

## 1. Domain model and validation

- [ ] 1.1 Add red `domain-platform` tests for the extended `EmailSettings`: `MailTransport::Smtps`, encryption mode compatibility (SMTP accepts none or STARTTLS, SMTPS accepts implicit TLS only, local sendmail requires only sender), default ports (25, 587, 465), blank host, zero or out-of-range port, sender address validation, sender display name, blank password preserving stored ciphertext, explicit clear, and environment override application for `mail.encryption` and `mail.from_name`; implement the model and validation and verify `cargo test -p domain-platform` passes.
- [ ] 1.2 Add red `domain-platform` tests for template variable metadata per `EmailTemplateKind` and placeholder validation rejecting unknown variables with 422; add the variable lists, validation, and rendering tests, then verify `cargo test -p domain-platform` passes.
- [ ] 1.3 Add red `domain-settings` tests that the `mail_notifications.*` keys, defaults, and environment overrides stay unchanged while toggle updates validate and report locked keys; implement any needed value-object validation and verify `cargo test -p domain-settings` passes.
- [ ] 1.4 Add red `domain-platform` tests for the mail delivery record model (recipient, template kind or subject, sender, transport host, attempt, outcome, error summary, timestamp, retry link) with no body, token, or credential fields; implement the entity and repository port and verify `cargo test -p domain-platform` passes.

## 2. Persistence and migration

- [ ] 2.1 Add a migration creating the mail delivery records table and mapping existing stored mail settings to the extended model with encryption defaults derived from transport and port and an empty sender display name; add backfill tests against seeded rows and verify with `cargo test -p persistence` and `just test-db` where the database is available.
- [ ] 2.2 Implement the Postgres mail delivery repository and contract tests for recording attempts, listing records and failures with pagination and filters, retrying a failed notification delivery, and pruning records older than 30 days; verify `cargo test -p persistence` passes and the entity parity test lists the new table.
- [ ] 2.3 Coordinate the delivery record schema with the active `add-server-notifications` change so unified notification deliveries reference the transport-level attempt instead of duplicating recipient and error fields; record the shared schema decision in both changes' design notes.

## 3. Mail service, transport, and delivery records

- [ ] 3.1 Add red `app-platform` tests for saving mail settings with encryption and sender name, effective settings with environment overrides, locked-field reporting, and password preservation and clearing; implement the service changes and verify `cargo test -p app-platform` passes.
- [ ] 3.2 Add red `kernel` mail adapter tests for SMTP with none and STARTTLS, SMTPS with implicit TLS, local sendmail, sender display name in the From header, and bounded error summaries for connection, TLS, authentication, and recipient failures without credentials; implement the transport changes and verify the kernel tests pass.
- [ ] 3.3 Add red `app-platform` tests for test mail to a supplied recipient through effective settings, success and failure reporting without changing saved settings, invalid recipient rejection, and refusal in demo mode or read-only configuration; implement the test mail flow and verify `cargo test -p app-platform` passes.
- [ ] 3.4 Add red tests for the transport-level delivery recording decorator: every outgoing attempt is recorded with recipient, subject or template kind, sender, transport host, attempt, outcome, error summary, and timestamp, no body or token is stored, failures are logged and swallowed so the triggering action completes, and records older than 30 days are pruned by the worker; implement the decorator, logging, and pruning job and verify the affected crate tests pass.

## 4. HTTP API, permissions, locks, and audit

- [ ] 4.1 Add red `http-platform` router tests for `GET` and `PUT /api/v1/email/settings` with the extended fields, password never returned, blank password preserving the stored one, explicit clear, environment-locked fields reported and refused with 403, and demo mode and read-only configuration refused with 403; implement handlers and DTOs and verify `cargo test -p http-platform` passes.
- [ ] 4.2 Add red `http-platform` router tests for `POST /api/v1/email/test` with a recipient body (`email update`, 422 invalid recipient, 204 success, 503 failure without changing settings, 403 in demo mode or read-only configuration); implement the handler and verify `cargo test -p http-platform` passes.
- [ ] 4.3 Add red `http-platform` router tests for `GET` and `PUT /api/v1/email/notifications` over the existing `mail_notifications.*` keys, template variable metadata and unknown-variable rejection on `PATCH /api/v1/email/templates/{id}`, and `GET /api/v1/email/deliveries` plus `POST /api/v1/email/deliveries/{id}/retry` (`email update`, retry only for failed notification deliveries, 403 for authentication mail and missing permission); implement handlers and verify `cargo test -p http-platform` passes.
- [ ] 4.4 Add red audit tests that settings saves, toggle saves, template edits and resets, and test sends record actor, changed fields or template, and outcome with password values redacted and never exposed; implement the audit entries and verify the audit tests pass.
- [ ] 4.5 Regenerate the OpenAPI document and frontend client with `just gen-api` and verify generated files match the generators.

## 5. Panel settings cleanup

- [ ] 5.1 Add red `http-settings` and `http-platform` tests that the panel settings API no longer exposes the mail group, mail test, or mail notification toggles while stored values and environment overrides remain readable through Mail settings; remove the email group and mail test from Panel Settings and verify the affected backend tests pass.
- [ ] 5.2 Keep `PanelNotificationSettings` and every caller reading the same `mail_notifications.*` keys and environment overrides; verify notification delivery tests still respect toggles and per-user preferences.

## 6. Admin Mail screen

- [ ] 6.1 Build the Mail screen at `/admin/mail` in the Settings category, replacing the to-be-constructed outgoing transport placeholder, with stacked Outgoing mail, Notification toggles, Email templates, and Delivery failures sections without page-level tabs, using the shared `ResourceTable`, side sheet, confirmation dialog, and form primitives; add red component tests for listing, saving, testing, editing, resetting, retrying, and no tabs, implement, and verify the frontend component tests pass.
- [ ] 6.2 Add permission and lock behavior to the Mail screen: hide mutation, test, edit, reset, and retry controls without `email update`, keep callers without `email view` and `email list` out of the route, render environment-locked fields read-only, mask the stored password with blank keeping it, and list supported variables in the template editor; add red tests for each and verify the frontend tests pass.
- [ ] 6.3 Remove the email group and mail test from the Panel Settings screen, reconcile the Settings category section list with the active `minimal-interface` Mail page split, update the parity component test and E2E navigation checks, and verify the frontend tests and the interface style guard (`bun run lint`) pass.

## 7. Docs, cleanup, and verification

- [ ] 7.1 Update `docs/agents/rest-api.md`, `docs/agents/frontend.md`, and `docs/agents/interface.md` for the Mail routes, Mail screen, and removed Panel Settings email group; remove dead backend and frontend code with no remaining callers.
- [ ] 7.2 Verify no secrets, bodies, tokens, or credentials are logged, recorded, returned by the API, or written to audit records, and that every new scenario in the `mail` delta spec maps to a test.
- [ ] 7.3 Run `just verify` and verify all backend, frontend, and E2E suites are green, including a transport-level delivery failure that leaves the triggering action successful and a locked-field save that is refused.

## Workflow follow-up

- Run `openspec validate --all --strict`, archive the change, and verify the merged specs.
