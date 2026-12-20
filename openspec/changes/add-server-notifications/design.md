# Design

## Context

See `proposal.md` for motivation. The current panel has two event paths that do not meet. Account and server notifications use `domain_notifications::NotificationEvent`, a closed enum called directly by `app-servers`, `app-backups`, `app-access`, and `app-auth` through the `Notifier` port; `app-notifications::NotificationService` gates on panel mail settings and the two per-server backup booleans, renders an email template, and sends through `leaf_kernel::mail::Mailer` with no delivery record and no retry. Webhooks use `domain_audit::AuditEvent`, a separate closed catalog with `server:<area>.<action>` names; `app_operations::WebhookAuditSink` wraps the audit sink and dispatches matching `webhooks` rows through `WebhookService`, which signs with `leaf_kernel::webhook::signature`, retries inline with `tokio::spawn` and `tokio::time::sleep`, and stores attempts in `webhook_deliveries`. The HTTP routes live in `http-operations/src/webhooks.rs` behind `Permission::LogList`, the server notification preference routes live in `http-notifications/src/lib.rs` behind server access, the worker prunes webhook deliveries with `RetentionPruner`, and the frontend has an admin Webhooks screen plus server Notifications and Webhooks pages. The active `minimal-interface` change already moves server pages into a server-scoped sidebar and keeps a Server settings page; this change builds on that shell and must reconcile its server page list when both land.

## Goals / Non-Goals

**Goals:**

- One notification pipeline for server events: event emission, subscription matching, channel delivery, delivery records, and retries live in one domain and application seam.
- Reuse the shared closed `AuditEvent` catalog as the single source of event names so activity, webhooks, and notifications cannot drift.
- Make email and webhook equal channel kinds with one delivery history, one retention policy, and one permission model.
- Keep global administrator webhooks and extension webhook types working while server webhooks become owner-manageable notification channels.

**Non-Goals:**

- Billing notifications, push/mobile/in-app inbox, or third-party chat providers beyond the existing webhook type registry.
- Replacing the mail transport, email templates, or admin notices.
- Changing the event names already stored in audit and activity history.
- Reworking extension registration of webhook types.

## Decisions

### One event catalog and one notification event envelope

Use `AuditEvent` from `domain-audit` as the closed event catalog for server notifications. Add a mapping from `NotificationEvent` kinds to audit events so existing callers keep emitting semantic events while the pipeline carries `{ event, server_id, recipient_ids, data }` with the same wire names as activity. Server channels subscribe to `server:` events; global channels keep the full catalog. The alternative of keeping two catalogs and a translation table at delivery time was rejected because every new event would need two registrations and drift silently. Account-only events (`user.created`, password change) remain in the notifications pipeline and use the email channel.

### Channels as first-class entities

`domain-notifications` gains `NotificationChannel` (id, scope, optional server id, kind, name, enabled, subscription list, webhook fields), `NotificationSubscription` (channel, event), `NotificationPreference` generalized from two booleans to per-event email choices, and `NotificationDelivery` (id, channel, event, recipient or endpoint host, attempt, status, outcome, error, attempted_at). Webhook validation, payload templates, signing, and the HTTP dispatcher move behind a channel transport port in `app-notifications`; the existing `app-operations` webhook type registry and extension points are exposed through a port instead of duplicated. Email is a second channel transport that reuses `Mailer`, `EmailTemplateRepository`, and the existing template kinds. The alternative of extending `webhooks` tables with email rows was rejected because it keeps the two concepts coupled and makes email delivery history awkward.

### Durable delivery and retries in the worker

Every accepted event creates a notification record and one delivery row per target channel and recipient. The HTTP handler returns without waiting for network I/O. The worker claims pending deliveries, sends them through the channel transport, records each attempt, and schedules retries with backoff up to the channel type's limit; terminal failures stay recorded for manual retry. This replaces the current `tokio::spawn` plus in-process sleep loop, which loses retries on restart and ties up a request task. Test delivery enqueues a sample delivery and returns `202` with the queued delivery id. Delivery rows survive channel soft-delete, and the existing retention setting prunes all delivery records. The alternative of keeping in-process retries was rejected because the worker is already the process that owns background jobs and retention.

### Preferences keep their scope and defaults

Per-user, per-server preferences become one row per user, server, and event for the email channel. Backup completion events keep their disabled defaults; other server events default to the installation mail setting so existing behavior is preserved. The preference API is server-scoped and derives the user from the verified session; an administrator or owner cannot set another user's preference through the server preference endpoint. Server-level channel configuration is separate from per-user email preferences so an owner can add a webhook without opting every user into email.

### Permissions split by scope

Server-scoped channel management, subscriptions, tests, and delivery history require the caller to be the server owner or an administrator with server access; subusers only manage their own preferences. Global webhook management stays administrator-only and requires the existing log permission, and the admin Webhooks screen becomes the global-channel surface over the same unified API. The HTTP layer keeps using `Actor` and `server_access`, never a client-supplied user or owner id, and returns `403` for insufficient permission and `404` for servers the caller cannot see. The alternative of keeping server webhooks behind the admin log permission was rejected because server owners cannot delegate or monitor their own endpoints.

### One Server settings Notifications card

The frontend adds a Notifications card to the Server settings page using the shared `ResourceTable` and sheet/dialog primitives. The table lists server channels with name, kind, events, status, and last delivery; row actions edit, test, delete, and open delivery history. The card also renders the caller's per-event email preferences and permission-gates channel controls. The separate server Notifications and Webhooks routes and sidebar entries are removed. The admin Webhooks screen, currently a to-be-constructed placeholder — its header plus a blurred inert table behind a `To be constructed` empty state, with a query that makes no API request and no controls — is rebuilt as global-channel management over the unified API, keeping its Monitoring navigation entry and removing the leftover server-scope selector, server-scoped webhook controls, and webhook-specific delivery screens with the placeholder. No page-level tabs are introduced, matching the interface spec.

### Admin Webhooks screen leftovers

The admin Webhooks screen, its `/admin/webhooks` route and Monitoring navigation entry, the admin Webhooks placeholder component test, the parity E2E navigation checks, the admin runtime `webhook_retention_days` and `webhook_timeout_seconds` settings, and the interface/frontend docs that list Webhooks under Monitoring are the leftover admin surface for this change. The active `minimal-interface` change keeps the screen at `/admin/webhooks` under Monitoring gated by the log permission and turns it into a to-be-constructed placeholder — its header plus a blurred inert table behind a `To be constructed` empty state, with a query that makes no API request and no controls, the same pattern as the Server settings Notifications placeholder card — until this change lands. It also keeps the Limits & Security Notifications card as an inert placeholder and removes the editable webhook timeout and retention controls until this change restores them with unified delivery records. This change replaces the placeholder with a screen that lists only global channels, creates and edits them through the unified channel API, tests and retries deliveries through the unified endpoints, and opens the unified delivery history. It SHALL NOT render a server scope selector or any server-scoped webhook controls. The runtime retention and timeout settings keep their stored keys for migration compatibility and apply to unified delivery records and attempts. The alternative of leaving the old webhook-only screen beside the unified server card was rejected because two delivery histories and two permission stories would drift.

### Audit and activity from one emission

Channel create, update, delete, and test write audit entries through the existing `AuditSink`, with secrets, headers, and endpoint paths redacted as the activity-log spec requires. Notification dispatch is triggered from the same audit/activity emission that stores the activity entry, so one event serves the feed and all matching channels. Delivery attempts live in the delivery history rather than flooding the activity feed; terminal failures remain visible there with the redacted endpoint host.

### Migration

The migration creates the generalized channel, subscription, preference, and delivery tables and backfills existing `webhooks` rows with `scope = 'server'` into webhook channels, preserving id, endpoint, events, type, template, headers, and secret. Existing `webhook_deliveries` rows map into the unified delivery history with their webhook id, and `server_notification_preferences` booleans map to per-event email preferences. Global webhooks stay in their existing configuration path and are read by the same delivery pipeline. The legacy server preference endpoint and server-scoped webhook routes are retired after the client is regenerated; existing `/api/v1/webhooks` global management remains. Old tables are dropped in a follow-up migration after one release of dual reads if needed.

## Risks / Trade-offs

- [Two event names drift while `NotificationEvent` callers are migrated] → map every kind to an `AuditEvent` in one place and add a contract test that every mapped event exists in the catalog and is allowed for server scope.
- [Durable retries can deliver duplicates after a worker crash] → carry the delivery id in a header and document at-least-once delivery; make channel transports idempotent where possible.
- [Owner-managed webhooks widen outbound request surface] → keep URL scheme validation, header newline rejection, timeout, redaction, and response handling in one transport; never expose stored secrets after creation.
- [Secret and endpoint leakage in audit entries] → reuse the audit redaction rules and add explicit redaction tests for channel create and update.
- [Preference and webhook data loss during backfill] → migrate inside one transaction, test the backfill against seeded rows, and keep delivery history readable after channel deletion.
- [Overlap with the active `minimal-interface` change's server pages requirement] → this change's delta modifies the main `servers` interface requirement and the implementation must update the active change's server page list in the same session rather than shipping two sidebar definitions.

## Migration Plan

1. Add the new tables and domain/application ports behind the existing `Notifier` and `AuditSink` seams.
2. Backfill server-scoped webhooks, deliveries, and backup preferences; keep global webhooks on their current path.
3. Switch callers and HTTP routes to the unified service, regenerate the OpenAPI client, move the frontend entry point into Server settings, and replace the admin Webhooks to-be-constructed placeholder with the unified global-channel screen.
4. Run retention over unified deliveries, remove legacy server routes and pages, and drop legacy tables once no reads remain. Rollback before the drop step restores the legacy routes while keeping newly recorded deliveries readable.
