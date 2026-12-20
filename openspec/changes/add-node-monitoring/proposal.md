# Proposal

## Why

Monitoring currently stores coarse samples (`cpu`, `memory`, `disk`, `bandwidth`, `load`) and basic alerts, while the node agent exposes only CPU, memory, and disk totals over a basic stats stream. Administrators need detailed node-exporter telemetry, queryable history, a per-server breakdown of node resources, and a real admin Monitoring area to diagnose performance and failures across nodes.

## What Changes

- **Node collection:** the node agent collects node_exporter metrics over loopback and reports normalized node and per-instance samples to the panel over the existing gRPC + mTLS `NodeAgent` service. Coverage includes CPU total and per core, memory and swap, load average, PSI pressure, temperatures, disk read/write throughput, disk usage per device and mount, disk errors, network throughput, errors, and drops per interface, interface up/down state, bond state and member interaction, GPU usage and VRAM when available, filesystem usage, and other useful node_exporter metrics.
- **Per-server breakdown:** the agent maps running containers, VMs, and game servers to their cgroups and network interfaces (veth/tap) and reports per-instance samples keyed by provider id; the panel attributes them to servers on the node and keeps unmapped usage in node totals.
- **History and retention:** the panel stores labeled time-series history at a configurable interval and retention window, makes ingestion idempotent, prunes expired samples without touching alerts or audit records, and keeps the existing coarse sample endpoints compatible.
- **Query API:** admin-only monitoring queries return fleet, node, and server metric series by metric family, label filter, time range, and optional step, including freshness metadata for stale nodes and last-known readings with age.
- **Alerts:** existing node offline, disk usage, CPU, RAM, RAID, and SMART alerts remain; new alert kinds cover disk read/write errors, monitored network device down, bond degradation, and GPU failure when a GPU is present. Active alerts are deduplicated and re-raised only after the condition clears and recurs.
- **CPU auto-suspension:** sustained CPU evaluation uses the collected per-server CPU series as well as the existing sample endpoint, preserving the threshold, window, action, notification, and audit behavior.
- **Admin Monitoring area:** the `/admin/monitoring` route becomes a real screen in the Monitoring category, gated by `monitoring view`, with stacked sections, time-range history charts, per-server breakdown, stale indicators, and alert acknowledgement. Charts use ReUI chart blocks `@reui/c-chart-18`, `@reui/c-chart-16`, `@reui/c-chart-12`, and `@reui/c-chart-1` as initial primitives, adapted to Leaf's shared interface primitives.
- **Node runtime:** the node container ships a colocated node_exporter and textfile collector directory for GPU metrics; a missing exporter degrades with a clear message while basic agent operations continue.

## Out of Scope

- External alert delivery channels (email, webhooks, paging) beyond the existing in-panel alerts.
- A full Prometheus/Grafana deployment, remote write, long-term object storage, or query language beyond the panel's metric query API.
- Billing, GPU partitioning, and hardware management features.
- Installing ReUI chart components in this planning step; installation is a task in the implementation change.

## Capabilities

### New Capabilities

None. Detailed node monitoring extends the existing `monitoring` capability and its seams in `agent-protocol`, `node-runtime`, `interface`, and `admin-console`.

### Modified Capabilities

- `monitoring`: full node-exporter metric coverage, per-server breakdown, metric history and retention, query API, stale-node behavior, extended alerts, CPU auto-suspension from collected samples, and detailed performance graphs.
- `agent-protocol`: a normalized node metrics collection call returning node and per-instance samples with exporter status over mTLS.
- `node-runtime`: node_exporter available alongside the agent in the node environment, with clear degradation when missing.
- `interface`: monitoring chart presentation requirements and no-tab Monitoring area navigation.
- `admin-console`: the Monitoring screen becomes available at `/admin/monitoring` with fleet and node health, metric sections, per-server breakdown, history charts, and alerts.

## Impact

`backend/crates/domain/domain-operations`, `backend/crates/app/app-operations`, `backend/crates/infra/persistence`, `backend/crates/infra/db-entities`, `backend/crates/infra/db-migration`, `backend/crates/infra/agent-client`, `backend/crates/node/agent-core`, `backend/crates/node/agent-grpc`, a new node metrics crate under `backend/crates/node/`, `backend/crates/proto`, `backend/crates/http/http-monitoring` (new) and `http-operations`, `backend/bins/api`, `backend/bins/worker`, `backend/bins/agent`, the node container image and agent scripts, frontend routes, admin navigation and screens, chart components installed from ReUI, generated API client, database migrations, OpenAPI, and E2E/component tests. `docs/agents/node.md` and `docs/agents/frontend.md` are updated when implementation lands.
