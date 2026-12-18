# Tasks

## 1. Plugins

- [ ] 1.1 Wire the extension host and extension point registry into the API binary so extension contributions populate permissions, webhook types, task types, providers, egg features, language packs, and render hooks
- [ ] 1.2 Add extension management HTTP routes (list, import, install, enable, disable, update, uninstall, reorder, settings) and hub routes (browse, search, install, update) with OpenAPI and generated client
- [ ] 1.3 Add the extension management and hub UI (list, import, enable/disable, settings form, reorder, hub browse/install)

## 2. Transfers

- [x] 2.1 Persist transfer batches and items and drive them from a worker loop: start queued items, advance finished items, stop and restart running servers, expire timed-out items
- [x] 2.2 Make batch cancellation abort the active item on the node, and guard node deletion against persisted batches
- [ ] 2.3 Add export/import transfer RPCs to the agent protocol with a scoped expiring credential and wire agent-client, agent-grpc, and providers
- [x] 2.4 Move selected backups and delete the rest on transfer success report, and ask the old node to delete its copy

## 3. Webhooks

- [x] 3.1 Dispatch webhook deliveries for panel-originated activity events across services
- [x] 3.2 Authenticate daemon activity ingestion with a node credential instead of an admin session
- [x] 3.3 Prune webhook deliveries and activity records on a worker schedule using the configured retention
- [x] 3.4 Apply the configured webhook timeout to the HTTP client and deliver test webhooks asynchronously

## 4. Agent protocol and servers

- [ ] 4.1 Add configuration update and install script RPCs to the agent protocol and wire provisioning, reinstall, and install outcome reporting
- [ ] 4.2 Add download backup and install logs RPCs and wire backup download and the install logs endpoint
- [ ] 4.3 Honor skip-install-scripts in provisioning and reinstall
- [ ] 4.4 Propagate suspension to the node and persist the suspended state even when the node is unreachable

## 5. Wings shim

- [ ] 5.1 Expose the daemon-facing remote endpoints from the panel with node credential authentication
- [ ] 5.2 Apply panel-side effects: transient state reset, interrupted restore recovery, transfer callbacks, backup moves, notifications, and SFTP denial activity

## 6. Console UI

- [x] 6.1 Add console command submission, history recall, row and font preferences, and the WebSocket failure banner

## 7. Remaining wiring

- [ ] 7.1 Record the API key used by a request in activity and run activity and webhook retention on a worker schedule
- [ ] 7.2 Validate installer environment, cache, queue, and session steps
- [ ] 7.3 Record changed fields in admin audit records for roles, eggs, mounts, backup hosts, webhooks, and database hosts
- [ ] 7.4 Make the installation default language a panel setting
- [x] 7.5 Enforce the node upload limit on regular file uploads
- [x] 7.6 Complete allocation admin fields (notes, locked, show_port) on create and view
- [x] 7.7 Serialize deployment placement in the database
- [x] 7.8 Allow daemon credentials on backup completion and failure endpoints and recover node restarts on a node reset report
- [x] 7.9 Run backup, restore, and transfer tasks asynchronously through the worker queue
