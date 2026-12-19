# Tasks

## 1. Domain model and event catalog

- [ ] 1.1 Add `NotificationChannel`, `NotificationSubscription`, generalized `NotificationPreference`, and `NotificationDelivery` entities and repository ports in `domain-notifications` with validation tests for endpoint, header, secret, empty subscription, and scope rules (red test first, then green).
- [ ] 1.2 Map every `NotificationEvent` kind to an `AuditEvent` in one place and add a contract test that every mapped event exists in the shared catalog and is allowed for the server scope.
- [ ] 1.3 Verify the domain crate tests pass and `domain` has no new outward dependencies.

## 2. Persistence and migration

- [ ] 2.1 Add migration tables for notification channels, subscriptions, preferences, and deliveries, and backfill server-scoped webhooks, their deliveries, and existing backup preferences (test the backfill against seeded rows).
- [ ] 2.2 Implement Postgres repositories and the repository contract tests for channel, subscription, preference, and delivery persistence, including delivery history surviving channel soft-delete.
- [ ] 2.3 Verify persistence tests pass and the entity parity test lists the new tables.

## 3. Notification orchestration and channels

- [ ] 3.1 Refactor `app-notifications` into the single notification service: resolve event recipients and subscribed channels, apply mail settings and per-user preferences, and fan out deliveries; add service tests for gating, preferences, and channel matching.
- [ ] 3.2 Implement the email channel transport reusing `Mailer`, templates, and mail settings, with tests for disabled mail, unverified addresses, and template rendering.
- [ ] 3.3 Implement the webhook channel transport reusing webhook type registry, extension points, payload templates, headers, and HMAC signing, with tests for signing, type templates, and validation.
- [ ] 3.4 Verify application service tests pass, including failure-swallowing so a delivery error never fails the triggering action.

## 4. Delivery records, retries, and worker

- [ ] 4.1 Replace inline retries with durable delivery work claimed by the worker, recording every attempt and retrying with backoff up to the type limit; add tests for retry counts, backoff scheduling, and terminal failure.
- [ ] 4.2 Add test delivery (`202` plus queued delivery), manual retry, endpoint-host-only failure logging, and retention pruning of unified deliveries driven by the runtime retention and timeout settings; add tests for each.
- [ ] 4.3 Verify worker and service tests pass, and that a delivery failure leaves the triggering action successful.

## 5. HTTP API and permissions

- [ ] 5.1 Add server notification endpoints for channels (list, create, update, delete, test), event catalog, delivery history, manual retry, and the caller's per-event preferences; enforce owner/administrator channel permission, subuser own-preference access, `403`/`404` behavior, and session-derived identity with router tests.
- [ ] 5.2 Keep global webhook routes behind the log permission, route them through the unified channel and delivery service, and add tests for the permission boundary.
- [ ] 5.3 Regenerate the OpenAPI document and frontend client and verify generated files match the generators.

## 6. Audit and activity integration

- [ ] 6.1 Record audit entries for channel create, update, delete, and test with secrets, headers, and endpoint paths redacted; add audit tests asserting redaction.
- [ ] 6.2 Trigger notification dispatch from the same activity event emission and test that one event stores the activity entry and dispatches matching channels.
- [ ] 6.3 Verify audit and activity tests pass and existing activity log scenarios remain green.

## 7. Frontend Server settings Notifications card

- [ ] 7.1 Build the Notifications card on the Server settings page with a `ResourceTable` of channels (name, kind, events, status, last delivery), create/edit sheet, test and delete actions, and delivery history view, with permission gating and no page-level tabs; add component tests for listing, create, test, delete, and history.
- [ ] 7.2 Add the signed-in user's per-event email preferences to the card with tests for saving preferences and hiding channel controls from unauthorized callers.
- [ ] 7.3 Remove the server Notifications and Webhooks routes and sidebar entries and update navigation and server detail tests accordingly.
- [ ] 7.4 Replace the admin Webhooks to-be-constructed placeholder (header plus blurred inert table behind a To be constructed empty state, with a query that makes no API request and no controls) with global-channel management on the unified API (list global channels, create/edit/test/delete, unified delivery history and manual retry), keep the Monitoring > Webhooks navigation entry gated by the log permission, remove the leftover server-scope selector and server-scoped controls, and update the placeholder component test and E2E navigation checks.
- [ ] 7.5 Verify frontend tests and the interface style guard (`bun run lint`) pass.

## 8. Migration, cleanup, and integration

- [ ] 8.1 Retire the legacy server preference endpoint and server-scoped webhook paths after the unified routes and client are in place, and remove dead backend code with no remaining callers.
- [ ] 8.2 Update affected docs and specs references, including reconciling the active `minimal-interface` server page list and admin Monitoring navigation (Activity Logs, Health, Webhooks), verify the admin Webhooks placeholder is replaced, and verify no stale server or admin Webhooks leftovers remain.
- [ ] 8.3 Run `just verify` and verify all backend, frontend, and E2E suites are green, including a seeded migration scenario that delivers through a migrated server webhook.

## Workflow follow-up

- Run `openspec validate --all --strict`, archive the change, and verify the merged specs.
