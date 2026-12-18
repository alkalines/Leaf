# Tasks

## 1. Plugins

- [x] 1.1 Wire the extension host and extension point registry into the API binary so extension contributions populate permissions, webhook types, task types, providers, egg features, language packs, and render hooks
- [x] 1.2 Add extension management HTTP routes (list, import, install, enable, disable, update, uninstall, reorder, settings) and hub routes (browse, search, install, update) with OpenAPI and generated client
- [x] 1.3 Add the extension management and hub UI (list, import, enable/disable, settings form, reorder, hub browse/install)

## 2. Transfers

- [x] 2.1 Persist transfer batches and items and drive them from a worker loop: start queued items, advance finished items, stop and restart running servers, expire timed-out items
- [x] 2.2 Make batch cancellation abort the active item on the node, and guard node deletion against persisted batches
- [x] 2.3 Add export/import transfer RPCs to the agent protocol with a scoped expiring credential and wire agent-client, agent-grpc, and providers
- [x] 2.4 Move selected backups and delete the rest on transfer success report, and ask the old node to delete its copy

## 3. Webhooks

- [x] 3.1 Dispatch webhook deliveries for panel-originated activity events across services
- [x] 3.2 Authenticate daemon activity ingestion with a node credential instead of an admin session
- [x] 3.3 Prune webhook deliveries and activity records on a worker schedule using the configured retention
- [x] 3.4 Apply the configured webhook timeout to the HTTP client and deliver test webhooks asynchronously

## 4. Agent protocol and servers

- [x] 4.1 Add configuration update and install script RPCs to the agent protocol and wire provisioning, reinstall, and install outcome reporting
- [x] 4.2 Add download backup and install logs RPCs and wire backup download and the install logs endpoint
- [x] 4.3 Honor skip-install-scripts in provisioning and reinstall
- [x] 4.4 Propagate suspension to the node and persist the suspended state even when the node is unreachable

## 5. Wings shim

- [x] 5.1 Expose the daemon-facing remote endpoints from the panel with node credential authentication
- [x] 5.2 Apply panel-side effects: transient state reset, interrupted restore recovery, transfer callbacks, backup moves, notifications, and SFTP denial activity

## 6. Console UI

- [x] 6.1 Add console command submission, history recall, row and font preferences, and the WebSocket failure banner

## 7. Remaining wiring

- [x] 7.1 Record the API key used by a request in activity and run activity and webhook retention on a worker schedule
- [x] 7.2 Validate installer environment, cache, queue, and session steps
- [x] 7.3 Record changed fields in admin audit records for roles, eggs, mounts, backup hosts, webhooks, and database hosts
- [x] 7.4 Make the installation default language a panel setting
- [x] 7.5 Enforce the node upload limit on regular file uploads
- [x] 7.6 Complete allocation admin fields (notes, locked, show_port) on create and view
- [x] 7.7 Serialize deployment placement in the database
- [x] 7.8 Allow daemon credentials on backup completion and failure endpoints and recover node restarts on a node reset report
- [x] 7.9 Run backup, restore, and transfer tasks asynchronously through the worker queue

## 8. Audit round 2

- [ ] 8.1 Consume extension points at runtime in the frontend (language packs, render hooks, admin screens) and expose extension task types in the schedule UI
- [ ] 8.2 Expose registered extension task types, execute them in the worker, make extension permissions grantable, and run extension background tasks
- [ ] 8.3 Align the webhook event catalog with emitted event names and dispatch daemon activity webhooks asynchronously
- [ ] 8.4 Filter administrative audit records out of server feeds and keep subuser records when hiding administrator activity
- [ ] 8.5 Enforce per-resource rate limits on allocation creation, backup restore, database creation, and schedule creation
- [ ] 8.6 Record the API key access token on service-level activity paths
- [ ] 8.7 Refuse power and lifecycle actions while the node is in maintenance
- [ ] 8.8 Drop server databases and reset allocation attributes on server deletion
- [ ] 8.9 Reserve free target allocations and select backups in batch transfers and fix queued-item expiry timing
- [ ] 8.10 Make worker retries idempotent for transfer, backup, and restore node requests
- [ ] 8.11 Fail server creation when no free allocation exists
- [ ] 8.12 Add the Suspended server state and transition the status on suspend and unsuspend
- [ ] 8.13 Restrict the node deletion guard to running transfer batches and add node terminal and DHCP rebuild endpoints and node view allocation and version details
- [ ] 8.14 Make allocation show_port hide the port in displayed addresses
- [ ] 8.15 Complete provider transfer and configuration support: Wings transfer provider, Incus cancel_transfer and full update_config, and agent extension backup adapters
- [ ] 8.16 Persist S3 multipart upload state across panel restarts
- [ ] 8.17 Add a game-server reinstall endpoint and flow
- [x] 8.18 Wire the installer language choice to the installation default language
- [ ] 8.19 Add the daemon remote routes to OpenAPI
- [ ] 8.20 Write the scheduler heartbeat file and use the configured installer marker path in the health probe
- [ ] 8.21 Use the override-aware mailer for notifications in the API and worker
- [x] 8.22 Honor the update entry setting and show update progress on the admin panel screen
- [ ] 8.23 Add the files tab to server detail
- [ ] 8.24 Load remaining interface strings from the language catalogs
