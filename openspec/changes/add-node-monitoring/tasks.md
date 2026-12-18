# Tasks

## 1. Domain model and monitoring rules

- [ ] 1.1 Add red domain tests for the metric family catalog covering node-level, `leaf_instance_*`, and `leaf_gpu_*` families with units and gauge/counter kinds, label validation, finite values, and observation time; implement the catalog and labeled `MetricSample` value object in `domain-operations::monitoring` and verify the tests pass.
- [ ] 1.2 Add red tests for metric query validation (time range, known families, label filters, step bounds, maximum points) and series grouping with freshness metadata; implement query and result types and verify the tests pass.
- [ ] 1.3 Add red tests for counter rate derivation with reset detection and gauge last-value/rate averaging downsampling; implement the rate and bucketing rules and verify the tests pass.
- [ ] 1.4 Add red tests for the extended `AlertKind` values (`DiskError`, `NetworkDeviceDown`, `BondDegraded`, `GpuFailure`), per-condition evaluation from samples (disk error increase, monitored interface down while ignoring loopback and ephemeral veth/tap, bond active below configured, GPU failure only when GPU metrics exist), and active-alert dedupe with condition-clear recurrence; implement the alert rules and verify the tests pass.
- [ ] 1.5 Add red tests for retention cutoffs and scrape/retention setting bounds; implement the retention policy and setting validation and verify the tests pass.
- [ ] 1.6 Extend the `MonitoringRepository` port with batch append, labeled series query, latest observation/freshness, retention prune, and active-alert lookup while keeping existing methods; add red contract tests covering idempotent batch append, labeled queries, freshness, pruning, and alert dedupe, then update the in-memory fake and verify the contract passes.

## 2. Persistence and history

- [ ] 2.1 Add a migration and entity update adding indexed `observed_at`, `labels`, and `kind` columns to `monitoring_samples` while preserving the existing payload and rows; verify the migration applies and existing rows decode.
- [ ] 2.2 Add red Postgres contract tests for idempotent batch writes, node and server labeled range queries, label filters, latest observation, and retention pruning; implement the Postgres `MonitoringRepository` methods with indexes and verify `just test-db` passes.
- [ ] 2.3 Add a red persistence test that retention pruning deletes only expired samples and leaves alerts and audit records intact; implement the bounded prune query and verify the test passes.

## 3. Agent collection and protocol

- [ ] 3.1 Add red tests in a new `node/agent-metrics` crate for parsing Prometheus text exposition into families, labels, values, and gauge/counter kinds, including malformed lines and missing type metadata; implement the parser and verify the tests pass.
- [ ] 3.2 Add red tests for the node_exporter HTTP source with a fake server covering success, timeout, connection failure, and shared in-flight scrape; implement the source and verify the tests pass.
- [ ] 3.3 Add red tests for the instance collector mapping provider instances to cgroup paths and veth/tap interfaces, emitting `leaf_instance_*` samples, omitting stopped instances, and falling back to provider `InstanceStats` when mapping is unavailable; implement the collector and verify the tests pass.
- [ ] 3.4 Add red tests for the optional GPU textfile writer emitting `leaf_gpu_*` families when GPU data is available and writing nothing when no GPU exists; implement the writer and verify the tests pass.
- [ ] 3.5 Add the `CollectNodeMetrics` RPC and batch/sample messages to `backend/crates/proto/proto/agent/v1/agent.proto`; add red protocol and agent-grpc tests for the batch mapping, per-instance grouping by provider id, exporter unavailable status, and mTLS rejection; implement the agent-grpc handler and mock deterministic batch and verify the tests pass.
- [ ] 3.6 Add agent configuration and composition for a managed or configured node_exporter (loopback URL, binary path, scrape timeout, textfile directory, instance collection), supervisor start/restart/backoff, and clear exporter-unavailable degradation; add red tests for missing exporter and supervisor failure; implement in `bins/agent` and verify the tests pass.
- [ ] 3.7 Update the node container image and node scripts to install and start node_exporter on loopback with the textfile collector directory and report missing node_exporter clearly; verify with the node runtime probe/tests described in `docs/agents/environment.md` (probe Docker access first and follow the environment permission rules).

## 4. Panel ingestion, alerts, and CPU policy

- [ ] 4.1 Add red `agent-client` tests for mapping `CollectNodeMetrics` into domain batches, reconnect after agent restart, and surfacing transport failures as node-unreachable; implement the adapter and verify the tests pass.
- [ ] 4.2 Add red service tests in `app-operations` for ingesting a batch: storing node and attributed server samples via provider-id-to-server lookup, leaving unmapped instances in node totals, refreshing node last-seen and coarse readings, and handling exporter-unavailable batches without fabricated values; implement the monitoring ingestion service and verify the tests pass.
- [ ] 4.3 Add red service tests for alert evaluation over ingested batches, including dedupe, condition-clear recurrence, new failure signals, and GPU absence; implement alert evaluation in the ingestion flow and verify the tests pass.
- [ ] 4.4 Add red service tests for CPU auto-suspension driven by collected per-server CPU series (sustained window, warning before window, alert-only, suspend with audit and notification) while preserving the existing sample-endpoint path; implement sustained-window computation and evaluation and verify the tests pass.
- [ ] 4.5 Add red worker loop tests with fakes and a fixed clock for polling online nodes at the configured interval, marking silent nodes offline/stale, skipping unreachable nodes without failing the cycle, and running retention pruning; implement the worker monitoring loop and retention job in `bins/worker` and verify the tests pass.
- [ ] 4.6 Add monitoring scrape-interval and retention-days settings with validation and environment-lock behavior; add red tests for defaults, bounds, and lock refusal; implement and verify the tests pass.

## 5. HTTP query API and compatibility

- [ ] 5.1 Create the `http-monitoring` crate with red router tests for the fleet overview, node metrics query, and server metrics query covering metric families, label filters, time range, step, freshness metadata, stale last-known responses, 422 validation, 404 unknown resources, and 403 permission checks; implement handlers, DTO mapping, permission checks (owner server visibility and `monitoring view`), and OpenAPI annotations, then verify the tests pass.
- [ ] 5.2 Add red tests that existing `/nodes/{id}/samples`, `/servers/{id}/samples`, and `/alerts` behavior remains compatible with the extended storage and new alert kinds, including alert acknowledgement; adjust the handlers and views as needed and verify the tests pass.
- [ ] 5.3 Mount `http-monitoring` in `bins/api` with the monitoring service wired to real repositories and agent client; verify API router tests and the generated OpenAPI includes the new endpoints.

## 6. Frontend admin Monitoring and charts

- [ ] 6.1 Install the ReUI chart blocks in the frontend workspace with `bunx --bun shadcn@latest add @reui/c-chart-18`, `bunx --bun shadcn@latest add @reui/c-chart-16`, `bunx --bun shadcn@latest add @reui/c-chart-12`, and `bunx --bun shadcn@latest add @reui/c-chart-1`; adapt `c-chart-18.tsx` (Crosshatch Area, generated export `Pattern`), `c-chart-16.tsx` (Glowing Dot Area, generated export `Pattern`), `c-chart-12.tsx` (Horizontal Bars, generated export `ChartVerticalBars`), and `c-chart-1.tsx` (Basic Bars, generated export `ChartBar`) into typed chart wrappers by removing sample data, sample copy, and `IconPlaceholder`, using local chart/card/badge components and minimal interface tokens; add red component tests for units, series labels, range display, and empty state, and verify they pass.
- [ ] 6.2 Add red navigation and route tests for a Monitoring section at `/admin/monitoring` under the Monitoring category gated by `monitoring view`, with non-permitted callers seeing no entry and being kept out of the route; add the section and replace the placeholder route, then verify the tests pass.
- [ ] 6.3 Regenerate the API client with `just gen-api`; add red component tests for the Monitoring fleet overview (nodes, status, stale age, exporter status, active alerts) and time-range selector; implement the hooks and screen shell and verify the tests pass.
- [ ] 6.4 Add red component tests for node sections and charts: CPU total and per-core, memory and swap, load and pressure, disk throughput/usage/errors, network interfaces up/down/errors/drops, bond state and members, temperatures/filesystem, GPU only when present, stale last-known rendering with age, and empty states; implement the stacked sections with the ReUI chart wrappers and verify the tests pass.
- [ ] 6.5 Add red component tests for per-server breakdown ranking and per-server charts using mapped metrics, including stopped-server history and unattributed usage not shown as a server; implement the breakdown section and verify the tests pass.
- [ ] 6.6 Add red component tests for active and past alerts on the Monitoring screen, new alert kinds, and acknowledgement; implement the alerts section and verify the tests pass.
- [ ] 6.7 Add red component tests for server performance graphs reading history and live stats together with the selected range; extend the server detail graphs and verify the tests pass.

## 7. End-to-end and verification

- [ ] 7.1 Extend the API E2E flow with the mock agent's deterministic metrics batch so ingestion stores node and server samples, an administrator queries fleet/node/server metrics, a stale node returns last-known data with age, and an alert can be acknowledged; verify the API E2E suite passes.
- [ ] 7.2 Extend the Playwright suite for the admin Monitoring screen: navigation permission gating, fleet and node charts, per-server breakdown, stale indicator, and alert acknowledgement; verify the browser E2E suite passes.
- [ ] 7.3 Update `docs/agents/node.md`, `docs/agents/environment.md`, and `docs/agents/frontend.md` with the node_exporter runtime, collection/query behavior links, and ReUI chart component locations; verify the references resolve.
- [ ] 7.4 Run `openspec validate --all --strict`, `just verify`, and confirm the full pipeline is green before marking the change complete.
