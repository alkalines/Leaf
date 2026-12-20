# Proposal

## Why

Server notifications and webhooks are two disconnected subsystems today: user notifications are direct email calls with no delivery records or retries, while server-scoped webhooks are admin-only configurations in a separate page that do not share events, preferences, or history with notifications. The panel needs one coherent notification system for servers where every event can be delivered through channels such as webhooks and email, with subscriptions, per-user and per-server preferences, delivery records, retries, permissions, and a single management entry point.

## What Changes

- **Unified notification model:** server notification events come from the shared closed event catalog (`server:<area>.<action>`), and every event recorded in the server activity stream can trigger notification channels subscribed to it.
- **Channels:** notifications are delivered through channels. A webhook channel sends signed HTTP deliveries with configurable endpoint, type, headers, payload template, and secret; an email channel sends through the configured mail transport to users who opted in. Global administrator webhooks remain available for global events and are managed from the admin Webhooks screen through the same unified channel and delivery model.
- **Event subscriptions:** each channel subscribes to events from the catalog for its scope; empty subscriptions and events outside the scope are rejected.
- **Preferences:** a user chooses per server and per event whether to receive email notifications. Existing backup completion preferences keep their disabled defaults, and preferences stay isolated per user and server.
- **Delivery records and retries:** every attempt across channels is recorded with event, channel, recipient or endpoint host, attempt number, status, outcome, and timestamp. Failed webhook deliveries retry with backoff up to the type limit, operators can retry a failed delivery manually, test deliveries return `202`, and retention prunes old records. Delivery failures never fail the triggering action.
- **Permissions:** the server owner or an administrator manages server channels, subscriptions, and delivery history; users manage only their own preferences; administrators with the log permission manage global webhooks. Identity is derived from the verified session.
- **UI entry point:** Server settings gains a Notifications card with a `ResourceTable` of server notification channels (create, edit, test, delete, delivery history) and the caller's email preferences. The separate server Notifications and Webhooks pages and sidebar entries are removed. The admin Webhooks screen is currently a to-be-constructed placeholder — its header plus a blurred inert table behind a To be constructed empty state, with no API calls or controls, the same pattern as the Server settings Notifications placeholder card — and this change replaces it with a screen that manages only global notification channels through the unified API, with unified delivery history, manual retry, and test actions; the leftover server-scope selector, server-scoped webhook controls, and webhook-specific delivery history are removed with the placeholder, and the admin runtime retention and timeout settings apply to unified delivery records. The Limits & Security Notifications card is likewise an inert placeholder until this change lands, and this change restores its webhook timeout and retention controls with the unified delivery records.
- **Audit and activity:** channel changes are audited with secrets, headers, and endpoint paths redacted, and notification delivery is driven from the same activity event emission.
- **Migration:** existing server-scoped webhook configurations become webhook channels and existing backup notification preferences remain in effect. **BREAKING** the server notification preference endpoint and server-scoped webhook management move to the unified server notification API and UI.

## Capabilities

### New Capabilities
- `server-notifications`: unified server notification events, channels, subscriptions, per-user and per-server preferences, delivery records and retries, permissions, management interface, audit integration, and migration of existing server webhooks and preferences.

### Modified Capabilities
- `notifications`: account and server notification events are delivered through configured channels, per-server preferences cover server events beyond backups, and delivery attempts are recorded.
- `webhooks`: server-scoped webhook configurations become server notification channels managed by the server owner or an administrator, with unified delivery history; global webhooks stay administrator-managed and the admin Webhooks to-be-constructed placeholder is replaced by the unified global-channel screen.
- `servers`: the server detail interface moves notification channels, delivery history, and preferences into a Notifications card on Server settings and drops the separate Notifications and Webhooks sidebar pages.

## Impact

Backend crates `domain-notifications`, `domain-operations`, `domain-audit`, `app-notifications`, `app-operations`, `http-notifications`, `http-operations`, `http-servers`, `http-core`, `infra/persistence`, `infra/db-entities`, `infra/db-migration`, `infra/jobs`, and the `api` and `worker` binaries; frontend Server settings, server detail routes and sidebar, the admin Webhooks screen and its runtime retention settings, the generated API client, and the affected backend, frontend, and E2E tests. Email transport, templates, global webhook types, and extension webhook types are reused. No billing work and no new external services.
