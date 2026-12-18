# Design

## Context

See proposal.md. Leaf is a Rust workspace (`backend/crates/`) with ports and adapters: `domain/*` holds entities and ports, `app/*` holds services, `infra/*` holds adapters, `http/*` holds resource routers, `node/*` holds the agent and providers, and `bins/*` are composition roots. The panel talks to nodes only through the gRPC `agent.v1.NodeAgent` service over mTLS. The frontend is React on TanStack with a generated client from `/api/openapi.json`; admin navigation lives in `frontend/src/components/admin/permissions.ts`, and `/admin/monitoring` currently redirects to `/admin/operations`.

Existing monitoring behavior lives in `domain-operations::monitoring`, `app-operations`, `http-operations` (`/nodes/{id}/samples`, `/servers/{id}/samples`, `/alerts`), and `persistence` (`monitoring_samples` and `alerts`). Samples are stored in a payload-jsonb aggregate table with `node_id`, `server_id`, and `metric` columns and are filtered in memory; alerts carry `AlertKind`, `AlertSeverity`, and acknowledgement state; CPU auto-suspension evaluates `CpuAutoSuspendPolicy` on server CPU samples. The agent currently serves `StreamNodeStats` with coarse CPU, memory, and disk totals, and `agent-grpc` exposes `NodeStatsSource`. The admin monitoring route is a redirect, and the admin-console spec still describes the screen as pending integration.

## Goals / Non-Goals

**Goals:**
- Collect the full node_exporter metric surface from each node, including per-device, per-mount, per-core, per-interface, bond, and GPU metrics when available.
- Keep all panel-to-node traffic on gRPC + mTLS with the existing `NodeAgent` service and agent pool.
- Store labeled history in Postgres with idempotent ingestion, configurable interval and retention, and indexed time-range queries.
- Attribute node metrics to servers on the same node using cgroup and interface mappings, with provider stats as a fallback.
- Preserve existing stale-node, threshold, CPU auto-suspension, alert, and performance-graph behavior while extending it.
- Build the admin Monitoring area with ReUI chart blocks as initial primitives, consistent with the minimal interface language.

**Non-Goals:**
- Running Prometheus, Grafana, or a remote-write pipeline beside the panel.
- External alert delivery, billing, or GPU partitioning.
- Replacing the existing basic `StreamNodeStats` call or breaking existing sample and alert endpoints.
- Installing ReUI components during planning.

## Decisions

### Collection pipeline in the node agent

A new `node/agent-metrics` crate owns the collection primitives with no panel dependencies: a Prometheus text exposition parser, a node_exporter HTTP source, an instance collector, and a GPU textfile writer. The agent manages a colocated node_exporter process (or uses a configured `node_exporter_url` for an externally managed instance) bound to loopback, with collectors for CPU, memory, load, pressure, diskstats, filesystem, netdev, netclass, bonding, hwmon/thermal, textfile, and mdadm enabled. The agent scrapes `http://127.0.0.1:9100/metrics` with a bounded timeout per collection; concurrent requests share one in-flight scrape so repeated panel calls do not multiply load.

Per-instance metrics are produced by the agent's instance collector rather than by scraping cgroups from the panel. For each running instance the provider reports (or the agent resolves through its provider mapping), the collector locates the workload's cgroup path and its network interfaces (veth/tap/bridge port), reads CPU, memory, block-IO, and interface counters, and emits `leaf_instance_*` families keyed by the provider id. Containers and VMs map through Incus cgroups and tap interfaces; game servers map through Docker container cgroups and veth pairs. When a cgroup or interface cannot be resolved, the collector falls back to the provider's `InstanceStats` for CPU, memory, and disk; network series are omitted for that instance rather than guessed. Stopped instances produce no live samples.

GPU metrics are optional. When the host exposes NVIDIA GPUs (through NVML or `nvidia-smi`) the agent writes normalized `leaf_gpu_*` families into node_exporter's textfile directory; other vendor exporters can drop compatible families into the same directory. With no GPU present, no GPU families are emitted and the panel reports GPU as unavailable.

The exporter process is supervised by the agent: it starts node_exporter on loopback, restarts it with backoff on failure, and reports its status. If the binary is missing or the scrape fails, the agent returns an exporter-unavailable status with the reason and keeps serving existing basic node stats. It never fabricates zero values.

### Protocol

The `agent.v1.NodeAgent` service gains one unary call, `CollectNodeMetrics(CollectNodeMetricsRequest) returns (NodeMetricsBatch)`. Unary polling is chosen over a long-lived stream so the panel worker owns the scrape cadence, retry, and backpressure, and so each batch maps cleanly to one storage interval. The batch carries the observation time, exporter availability, version, and error reason, node-level `MetricSample` entries, and `InstanceMetricBatch` entries keyed by provider id. Each sample carries the normalized metric family name, labels, value, and gauge or counter kind. Node-level family names match node_exporter (`node_cpu_seconds_total`, `node_disk_read_bytes_total`, `node_network_up`, `node_bonding_active`, and so on); per-instance families use the `leaf_instance_*` prefix. The existing `StreamNodeStats` call and mTLS transport stay unchanged.

The agent-client adapter maps the proto batch into domain types and keeps the existing lazy connection and reconnect behavior. A transport failure surfaces as a node-unreachable error, which the worker treats as a stale node rather than an empty batch.

### Per-server attribution

The agent returns per-instance samples keyed by provider id. The panel resolves each provider id to a server on that node through the server repository; the server record already persists `provider_id`. Matched samples are stored with the server id and node id. Unmatched provider ids stay in node totals and are excluded from per-server views; the node view may show unattributed usage as part of the node aggregate but never invents a server. Server samples carry the same metric families and labels as node samples so the same query and chart code serves both levels.

### Storage, history, and retention

A migration extends `monitoring_samples` with indexed `observed_at timestamptz`, `labels jsonb`, and `kind` columns while retaining the existing payload for compatibility. The repository writes a batch in one transaction, computes a canonical label key, and upserts on `(node_id, server_id, metric, labels_key, observed_at)` so retries and duplicate scrapes are idempotent. Indexes cover `(node_id, metric, observed_at)`, `(server_id, metric, observed_at)`, and `(observed_at)` for retention pruning. Existing coarse sample rows remain valid with empty labels and gauge kind.

The worker ingestion loop polls online nodes at the configured scrape interval (default 30 seconds, validated between 5 and 300 seconds), stores node and attributed server samples, refreshes the node's last-seen timestamp and coarse readings, and updates freshness. Retention defaults to 30 days (validated between 1 and 365 days); a worker job deletes samples older than the cutoff in bounded batches. Alerts and audit records are never pruned by retention. Both settings live in panel settings with environment-lock support; a change takes effect on the next worker cycle without restarting the panel.

Counter samples are stored as raw cumulative values. The query layer derives rates for counters from consecutive points with reset detection (a decrease means a counter reset and yields a zero-rate interval rather than a negative spike). Gauges are returned as observed. When a `step` is requested, gauge series are downsampled by last value and rate series by average per bucket; a step that would exceed the maximum points per series is rejected with 422 so responses stay bounded.

### Query API and stale behavior

New routes live in a `http-monitoring` crate under `/api/v1/monitoring`: a fleet overview listing nodes with status, last observation, stale flag and age, exporter status, current summary, and active alert count; a node metrics query; and a server metrics query. Queries accept metric families, label filters, `from`, `to`, optional `step`, and return series grouped by labels with unit, kind, points, and freshness metadata. Node and fleet queries require `monitoring view`; server queries require server visibility for owners and `monitoring view` for administrators. Invalid ranges, unknown families, and too-small steps return 422, unknown nodes or servers 404, and missing permission 403.

Freshness comes from the latest stored observation for the node and the node's liveness threshold. A node that stops reporting is marked offline by the existing liveness rules; monitoring queries then return the last-known series with `stale: true`, `last_observed_at`, and `age_seconds` instead of an empty result. Existing `/nodes/{id}/samples`, `/servers/{id}/samples`, and `/alerts` routes remain and read the extended table, so existing clients continue to work.

### Alert integration and CPU auto-suspension

`AlertKind` gains `DiskError`, `NetworkDeviceDown`, `BondDegraded`, and `GpuFailure`. Alert evaluation runs after each ingested batch in the worker: disk usage thresholds use the existing configured threshold; disk errors trigger on an increase in read or write error counters; a monitored physical, bond, or bridge interface triggers when it transitions from up to down (loopback and ephemeral veth/tap interfaces are ignored); bond degradation triggers when active slaves are fewer than configured slaves; GPU failure triggers on a GPU error counter increase or a previously present GPU disappearing, and is skipped entirely when no GPU metrics exist. Existing node offline, SMART, RAID, server CPU/RAM/disk, bandwidth, and CPU auto-suspend alerts remain.

Active alerts are deduplicated by `(kind, node, server, subject label)` while unacknowledged; the evaluator tracks condition edges in memory and in the stored alert state so a persisting condition does not spam and a condition that clears and recurs raises a new alert after the previous one is acknowledged. Acknowledgements keep the existing actor and timestamp behavior.

For CPU auto-suspension, ingestion records each attributed server's CPU percentage as a `cpu` server sample and computes the sustained duration from consecutive samples within the server's policy window. The existing `CpuAutoSuspendPolicy` validation and outcome logic stays authoritative: warning before the window, suspend with notification and audit when enabled, alert only otherwise, and the existing sample endpoint path continues to evaluate policy directly.

### Admin Monitoring interface and ReUI charts

The `/admin/monitoring` route replaces the minimal-interface placeholder (which today redirects to `/admin/operations`) with the Monitoring screen. A `monitoring` section lives in the Monitoring category in `frontend/src/components/admin/permissions.ts` alongside Operations, gated by `monitoring view`, so callers without the permission see neither the navigation entry nor the route. The screen uses a page header with a time-range selector and refresh control, a fleet summary with stale nodes, exporter issues, and active alerts, a node selector, and stacked sections (no page-level tabs): CPU total and per-core, memory and swap, load and pressure, disk throughput, usage per device and mount, and errors, network interfaces with throughput, errors, drops, and up/down state, bonds with member state, GPU usage and VRAM only when present, temperatures and filesystem, per-server breakdown with ranking and per-server charts, and active/past alerts with acknowledgement. A stale node renders last-known charts with a stale badge and age.

Charts use the ReUI chart blocks as initial primitives. Install them in the frontend workspace with the exact commands (not run during planning):

```console
$ bunx --bun shadcn@latest add @reui/c-chart-18
$ bunx --bun shadcn@latest add @reui/c-chart-16
$ bunx --bun shadcn@latest add @reui/c-chart-12
$ bunx --bun shadcn@latest add @reui/c-chart-1
```

The installed blocks and their generated components are:

- `@reui/c-chart-18` — `c-chart-18.tsx`, block "Crosshatch Area" (stacked area chart, generated export `Pattern`), registry dependencies `@reui/badge`, `card`, `chart`.
- `@reui/c-chart-16` — `c-chart-16.tsx`, block "Glowing Dot Area" (single-series area chart, generated export `Pattern`), registry dependencies `@reui/badge`, `card`, `chart`.
- `@reui/c-chart-12` — `c-chart-12.tsx`, block "Horizontal Bars" (horizontal bar chart, generated export `ChartVerticalBars`), registry dependencies `@reui/badge`, `card`, `chart`.
- `@reui/c-chart-1` — `c-chart-1.tsx`, block "Basic Bars" (vertical bar chart, generated export `ChartBar`), registry dependencies `@reui/badge`, `card`, `chart`.

Each generated block contains sample data, sample copy, an `IconPlaceholder` import, and an example `Card`; implementation replaces those with typed props for real series, removes the placeholder import, uses Leaf's local chart/card/badge components, and adapts styling to the minimal interface tokens. Planned usage: `c-chart-18` for stacked CPU per-core and disk read/write throughput, `c-chart-16` for single-series trends such as CPU total, memory, load, GPU utilization/VRAM, and temperature, `c-chart-12` for per-server breakdown rankings and per-interface/per-device comparisons, and `c-chart-1` for bucketed history bars such as filesystem usage per mount and interface throughput. Charts show units, labeled series, the selected time range, an empty state when no history exists, and a stale indicator with age.

### Persistence and query ports

`domain-operations::monitoring` is extended with a metric family catalog, labeled sample value objects, query and series result types, freshness metadata, exporter status, retention policy, and the new alert kinds and evaluation rules. `MonitoringRepository` gains batch append, labeled series query, latest observation/freshness, retention prune, and active-alert lookup methods; existing methods remain for compatibility. The in-memory fake and Postgres adapter both run the same contract suite, and the Postgres adapter is covered by the database tests. `app-operations` gains a focused monitoring module/service for ingestion, query, alert evaluation, CPU auto-suspension, and retention, keeping the existing `OperationsService` methods working.

## Risks / Trade-offs

- [Postgres stores raw node-exporter time series] → retention is configurable and bounded, ingestion is batched and idempotent, indexes cover node/server/time queries, and query steps are capped; if volume grows beyond a single Postgres node, a time-series store can replace the repository adapter without changing the domain or API.
- [Per-instance cgroup and interface mapping is provider-specific] → the agent isolates mapping behind a collector with provider fallback to `InstanceStats`; unmapped metrics remain in node totals and are never attributed to the wrong server.
- [GPU support varies by vendor] → GPU families are optional and supplied through the textfile collector; absence hides GPU UI and alerts instead of producing empty charts or false failures.
- [Alerting on node_exporter signals can be noisy] → network and bond alerts ignore loopback and ephemeral interfaces, active alerts are deduplicated per condition key, and GPU alerts only run when GPU metrics exist.
- [ReUI blocks ship demo code] → generated blocks are treated as owned source, stripped of sample data and placeholder imports, and adapted to the minimal interface contract; component tests cover the adapted chart wrappers.
- [Existing monitoring code mixes operations and monitoring] → this change keeps existing paths working and adds a focused monitoring module and `http-monitoring` crate rather than rewriting unrelated operations behavior.

## Testing

Domain tests cover metric family validation, query validation, rate and reset handling, freshness, alert rules and dedupe, and retention cutoffs. Agent tests cover Prometheus parsing, exporter unavailability, instance mapping and fallback, GPU absence, and the proto mapping with a fake source. Repository contract tests run against the in-memory fake and Postgres, including idempotent batch writes, labeled range queries, freshness, and pruning. App tests cover ingestion with fakes, attribution, stale transitions, alert evaluation, and CPU auto-suspension. HTTP router tests cover permissions, query validation, stale responses, and existing sample/alert compatibility. Frontend component tests cover navigation gating, the Monitoring screen sections, ReUI chart wrappers, empty and stale states, per-server breakdown, and alert acknowledgement. E2E covers the mock agent emitting synthetic metrics through ingestion to the API and admin Monitoring screen, including a stale node and alert acknowledgement.
