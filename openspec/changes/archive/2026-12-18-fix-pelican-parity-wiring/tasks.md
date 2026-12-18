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

- [x] 8.1 Consume extension points at runtime in the frontend (language packs, render hooks, admin screens) and expose extension task types in the schedule UI
- [x] 8.2 Expose registered extension task types, execute them in the worker, make extension permissions grantable, and run extension background tasks
- [x] 8.3 Align the webhook event catalog with emitted event names and dispatch daemon activity webhooks asynchronously
- [x] 8.4 Filter administrative audit records out of server feeds and keep subuser records when hiding administrator activity
- [x] 8.5 Enforce per-resource rate limits on allocation creation, backup restore, database creation, and schedule creation
- [x] 8.6 Record the API key access token on service-level activity paths
- [x] 8.7 Refuse power and lifecycle actions while the node is in maintenance
- [x] 8.8 Drop server databases and reset allocation attributes on server deletion
- [x] 8.9 Reserve free target allocations and select backups in batch transfers and fix queued-item expiry timing
- [x] 8.10 Make worker retries idempotent for transfer, backup, and restore node requests
- [x] 8.11 Fail server creation when no free allocation exists
- [x] 8.12 Add the Suspended server state and transition the status on suspend and unsuspend
- [x] 8.13 Restrict the node deletion guard to running transfer batches and add node terminal and DHCP rebuild endpoints and node view allocation and version details
- [x] 8.14 Make allocation show_port hide the port in displayed addresses
- [x] 8.15 Complete provider transfer and configuration support: Wings transfer provider, Incus cancel_transfer and full update_config, and agent extension backup adapters
- [x] 8.16 Persist S3 multipart upload state across panel restarts
- [x] 8.17 Add a game-server reinstall endpoint and flow
- [x] 8.18 Wire the installer language choice to the installation default language
- [x] 8.19 Add the daemon remote routes to OpenAPI
- [x] 8.20 Write the scheduler heartbeat file and use the configured installer marker path in the health probe
- [x] 8.21 Use the override-aware mailer for notifications in the API and worker
- [x] 8.22 Honor the update entry setting and show update progress on the admin panel screen
- [x] 8.23 Add the files tab to server detail
- [x] 8.24 Load remaining interface strings from the language catalogs

## 9. Audit round 3

- [x] 9.1 Check extension update sources, report available updates, and update an extension from its update source
- [x] 9.2 List registered task types in the schedule task UI and list server permissions in the subuser permission UI
- [x] 9.3 Validate schedule imports through the task type registry and enforce the task limit, task permissions, and backup limits
- [x] 9.4 Import the eggs chosen in the installer into the panel egg library on completion
- [x] 9.5 Move the remaining hardcoded interface strings into the language catalogs
- [x] 9.6 Support filtering and sorting on the node collection
- [x] 9.7 Record the new permission set in the subuser change activity record
- [x] 9.8 Implement backup creation, deletion, restore, and download for Incus instances
- [x] 9.9 Drop the extension backup adapter from the node protocol requirement; the agent supports node-local and S3 stores only

## 10. Audit round 4

- [x] 10.1 Read mail notification toggles from the panel settings document, add backup and restore event toggles, and apply the panel backup throttle to hosted and scheduled backups
- [x] 10.2 Seed default email templates, render notification and account emails through the templates with variables, and keep reset working
- [x] 10.3 Show notice titles and content to addressed users with dismissal and allow addressing selected users
- [x] 10.4 Add backup plan scheme, process and I/O priority, I/O speed limit, chain rotation counts, and backup host targets with 422 on missing scheme and strict cron validation
- [x] 10.5 Run plan-driven scheduled backups in the worker, skip and record suspended servers, and rotate hosted backups with chain awareness
- [x] 10.6 Create a task and restoring state for hosted, S3, and URL restores
- [x] 10.7 Back up server databases and the panel database to a reported location, require confirmation and log panel restores, encrypt backup server credentials, and expose credentials in the admin form
- [x] 10.8 Page, filter, and sort the remaining collection endpoints with the data and meta envelope
- [x] 10.9 Rate limit only the login route and return problem+json on 429
- [x] 10.10 Document health and WebSocket routes in the OpenAPI document
- [x] 10.11 Exclude private nodes from automatic placement
- [x] 10.12 Check incompatible extensions in the update preflight through the loaded extension host and replace the installation through the external updater
- [x] 10.13 Give the worker webhook service the extension points so extension webhook types keep templates and retries
- [x] 10.14 Create tasks for provisioning and lifecycle operations and pass template and ISO selection to the node
- [x] 10.15 Refuse rename, description, image, and icon changes with 409 while a server is in a conflict state

## 11. Audit round 5

- [x] 11.1 Execute manual and scheduled backups against legacy destinations: enqueue the job, call the node, enforce the limit and concurrency, honor the plan target destination, and support download, delete, and restore for legacy destination backups
- [x] 11.2 Run S3 and URL restores asynchronously through worker jobs instead of inline in the HTTP handler
- [x] 11.3 Keep node maintenance status through the worker heartbeat, update resource readings from the node, add network to the stats snapshot, and accept the locked flag on bulk allocations
- [x] 11.4 Use the panel SMTP settings for account emails and render and send the server, bandwidth, auto-suspend, and task failure templates
- [x] 11.5 Allow editing a notice through the API and the admin form
- [x] 11.6 Add field filters and sorting to the remaining paginated collections (backup destinations, plans, hosts, databases, eggs, mounts, roles)
- [x] 11.7 Apply display width and navigation layout settings in the shell, expose console row and font settings in the interface, and make random database host selection configurable
- [x] 11.8 Accept hostname and organization ownership when creating a server

## 12. Audit round 6

- [x] 12.1 Derive the eight-character short id from the random part of the server id so servers created together do not collide
- [x] 12.2 Refuse a legacy destination restore on a server that is not installed with 409
- [x] 12.3 Add the emitted file, lifecycle, transfer, backup, and database events to the webhook catalogs
- [x] 12.4 Return 403 and record an SFTP denial activity event for an authenticated user who is not a subuser
- [x] 12.5 Enforce node-restricted visibility on the deployable list, bulk power, and media refresh endpoints
