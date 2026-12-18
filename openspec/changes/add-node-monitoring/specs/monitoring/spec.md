# Spec Delta

## MODIFIED Requirements

### Requirement: Node monitoring
An administrator SHALL read a node's current CPU (overall and per core), memory and swap, load, pressure, temperatures, disk throughput, usage per device and mount, disk errors, network throughput, errors, drops, interface state, bonds and members, GPU usage and VRAM when present, filesystem usage, and services. Stale nodes SHALL report last-known readings with age, an unavailable exporter SHALL be reported without fabricated readings, and RAM or disk usage over threshold SHALL lock the node.

#### Scenario: Node readings read
- **WHEN** an administrator opens a node's monitoring
- **THEN** current CPU, memory, disk, load, and services appear

#### Scenario: Per-core and per-device detail read
- **WHEN** an administrator opens a node's monitoring on a multi-core host with several disks and mounts
- **THEN** total and per-core CPU usage, disk read and write throughput, and disk usage per device and mount appear

#### Scenario: Network and bond state read
- **WHEN** a node has physical interfaces, a bond, and active bond members
- **THEN** per-interface throughput, errors, drops, up or down state, and bond state with member interaction appear

#### Scenario: GPU metrics read when available
- **WHEN** a node has a GPU and GPU metrics are collected
- **THEN** GPU usage and VRAM usage appear for that node

#### Scenario: GPU absent
- **WHEN** a node has no GPU metrics
- **THEN** no GPU readings appear and no GPU failure is reported

#### Scenario: Exporter unavailable
- **WHEN** the node agent cannot reach node_exporter
- **THEN** the monitoring view reports the exporter as unavailable with the reason, does not show fabricated zero readings, and still shows basic node readings

#### Scenario: Unreachable node shows last-known
- **WHEN** a node stops reporting
- **THEN** the monitoring view shows the last readings with their timestamp and age

#### Scenario: Node locked on RAM threshold
- **WHEN** a node's RAM usage crosses the configured threshold
- **THEN** the node is locked and refuses new server creation until usage drops below the threshold

### Requirement: Server load and utilization
An administrator SHALL view per-node server load rankings, per-server history for CPU, memory, disk, and bandwidth, and a per-server breakdown of node metrics mapped from workload cgroups and interfaces. History SHALL be stored at a configurable interval and queryable by range, metric, and labels. Server CPU, RAM, and disk thresholds SHALL raise alerts when exceeded. Stopped servers keep history without new samples, and unmapped instances stay in node totals.

#### Scenario: Load ranking
- **WHEN** an administrator opens the server load view
- **THEN** servers are ranked by current load

#### Scenario: Utilization history query
- **WHEN** an administrator requests a server's CPU history for a day
- **THEN** time-series points at the storage interval are returned

#### Scenario: Per-server breakdown of node metrics
- **WHEN** a container, VM, or game server is running on a node
- **THEN** its CPU, memory, disk, and network usage appears attributed to that server alongside node totals

#### Scenario: Per-server network mapping
- **WHEN** a server workload has a mapped veth or tap interface
- **THEN** its network throughput, errors, and drops appear in the server breakdown with the interface label

#### Scenario: Stopped server keeps history
- **WHEN** a server stops running
- **THEN** it produces no new live samples and its previously stored history remains queryable

#### Scenario: Unmapped instance stays in node totals
- **WHEN** an instance on the node has no matching server record
- **THEN** its usage remains in node totals and is not presented as a server

#### Scenario: Utilization alert recorded
- **WHEN** a server sample exceeds its configured RAM threshold
- **THEN** a system alert record is written with the server and reading

### Requirement: System alerts
The panel SHALL raise alerts for node offline, disk usage threshold, CPU, RAM, RAID degradation, SMART failure, disk errors, monitored network device down, bond degradation, and GPU failure when a GPU is present, and SHALL list active and past alerts with severity. Repeated samples SHALL NOT duplicate an active alert; a cleared condition that recurs SHALL raise a new alert. Acknowledging an alert SHALL clear it from the active list.

#### Scenario: Disk threshold alert
- **WHEN** a node's disk usage crosses the configured threshold
- **THEN** a disk alert appears in the active list

#### Scenario: Disk error alert
- **WHEN** a node's disk read or write error counter increases
- **THEN** a disk error alert appears in the active list with the device

#### Scenario: Network device down alert
- **WHEN** a monitored physical, bond, or bridge interface goes down
- **THEN** a network device alert appears in the active list with the interface

#### Scenario: Ephemeral interface ignored
- **WHEN** a loopback or ephemeral veth or tap interface goes down
- **THEN** no network device alert is raised for it

#### Scenario: Bond degraded alert
- **WHEN** a bond has fewer active members than configured members
- **THEN** a bond degraded alert appears in the active list with the bond

#### Scenario: GPU failure alert
- **WHEN** a node with GPU metrics reports a GPU error or a previously present GPU disappears
- **THEN** a GPU failure alert appears in the active list

#### Scenario: No GPU alert without GPU
- **WHEN** a node has no GPU metrics
- **THEN** no GPU failure alert is raised for it

#### Scenario: Duplicate condition does not duplicate alerts
- **WHEN** repeated samples keep reporting an already-active condition
- **THEN** the active list keeps one alert for that condition

#### Scenario: Condition recurrence raises a new alert
- **WHEN** a condition clears and later recurs after its previous alert was acknowledged
- **THEN** a new active alert is raised

#### Scenario: Alert acknowledged
- **WHEN** an administrator acknowledges an alert
- **THEN** it moves to the past list with the acknowledging actor

### Requirement: CPU-threshold auto-suspension
A server SHALL carry a CPU threshold percentage, a time window, and whether crossing it alerts or suspends. The threshold SHALL be between 1 and 100, the window SHALL be a positive multiple of five minutes, and at least one action SHALL be selected when the threshold is enabled. Sustained CPU above the threshold for the window SHALL trigger the configured action and record the event.

#### Scenario: Auto-suspend on sustained CPU
- **WHEN** a server's CPU stays above its threshold for the window with suspend selected
- **THEN** the server is suspended, the owner is notified, and the event is recorded

#### Scenario: Sustained CPU from collected samples
- **WHEN** collected per-server CPU samples stay above the threshold for the window
- **THEN** the configured action is evaluated as for a sample posted through the sample endpoint

#### Scenario: Warning before suspension
- **WHEN** a server's CPU crosses the threshold but the window has not elapsed
- **THEN** the owner receives a warning notification and no action is taken

#### Scenario: Alert-only configuration
- **WHEN** a server has the threshold enabled with alert only
- **THEN** an alert is raised and the server is not suspended

#### Scenario: Invalid threshold settings rejected
- **WHEN** a server is saved with a CPU threshold outside 1 to 100, a non-multiple-of-five window, or no selected action
- **THEN** the response is 422

### Requirement: Performance graphs
The interface SHALL chart CPU, memory, disk, and bandwidth history per server and per node, and SHALL chart live stats alongside history where both exist. Node charts SHALL cover per-core CPU, memory and swap, load, pressure, disk, network, bonds, temperatures, and GPU when available. Charts SHALL show the selected range and units and mark stale data with the age of the last reading.

#### Scenario: Server chart renders history
- **WHEN** the owner opens a server's graphs
- **THEN** CPU, memory, disk, and bandwidth charts render from history

#### Scenario: Node charts render detailed history
- **WHEN** an administrator opens a node's monitoring charts
- **THEN** CPU per core, memory, disk, network, bond, and temperature charts render from stored history, with GPU charts when available

#### Scenario: Range and units shown
- **WHEN** an administrator selects a time range for a chart
- **THEN** the chart renders points for that range and labels its units

#### Scenario: Stale chart marked
- **WHEN** a node stops reporting and its history is charted
- **THEN** the last-known series are shown with a stale indicator and the age of the last reading

## ADDED Requirements

### Requirement: Metric history storage and retention
The panel SHALL store node-exporter metric samples for each node and mapped server with their metric family, labels, kind, value, and observation time. Ingestion SHALL be idempotent for a repeated batch and SHALL keep the configured storage interval between samples. The panel SHALL retain history for a configurable number of days, SHALL prune samples older than the retention window without deleting alerts or audit records, and SHALL keep existing coarse sample endpoints compatible.

#### Scenario: Node and server samples stored with labels
- **WHEN** a node reports a metrics batch with node and per-instance samples
- **THEN** the samples are stored with their node, mapped server, metric family, labels, kind, value, and observation time

#### Scenario: Repeated batch is idempotent
- **WHEN** the same metrics batch is ingested twice
- **THEN** the stored samples are not duplicated

#### Scenario: Retention prunes old samples
- **WHEN** samples are older than the configured retention window
- **THEN** they are pruned while samples inside the window remain

#### Scenario: Alerts survive pruning
- **WHEN** retention pruning runs
- **THEN** alerts and audit records are not deleted

#### Scenario: Existing sample endpoints remain compatible
- **WHEN** a client posts or lists coarse samples through the existing node or server sample endpoints
- **THEN** the request succeeds with the same observable behavior as before

### Requirement: Monitoring query API
An administrator with monitoring view permission SHALL query fleet, node, and server metrics by family, label filters, range, and optional step, receiving series grouped by labels with units, points, and freshness (last observation, stale, age). Unavailable nodes SHALL return last-known series marked stale, and owners SHALL query their server's history. Invalid queries SHALL return 422, unknown resources 404, and missing permission 403.

#### Scenario: Fleet query
- **WHEN** an administrator with monitoring view permission queries the fleet
- **THEN** each node appears with status, freshness, exporter status, and current summary

#### Scenario: Node metric query with label filter
- **WHEN** an administrator queries a node's network metrics filtered by interface
- **THEN** only series for that interface are returned with labels and points

#### Scenario: Server query by owner
- **WHEN** a server owner queries history for that server
- **THEN** the server's series are returned

#### Scenario: Stale node last-known
- **WHEN** an administrator queries metrics for a node that stopped reporting
- **THEN** the last-known series are returned marked stale with the age of the last observation

#### Scenario: Invalid query rejected
- **WHEN** a caller queries with an invalid range, unknown metric family, or too-small step
- **THEN** the response is 422

#### Scenario: Unauthorized query refused
- **WHEN** a caller without monitoring view permission queries fleet or node metrics
- **THEN** the response is 403

### Requirement: Node exporter collection and degradation
The node agent SHALL collect node-level metrics from a colocated node_exporter over loopback and per-instance metrics mapped from workload cgroups and interfaces, reporting exporter availability and version with each collection. When node_exporter is missing or fails, the agent SHALL report it unavailable with the reason, keep serving basic node stats, and never fabricate values. GPU families SHALL be absent when no GPU is present.

#### Scenario: Collection includes node and per-instance samples
- **WHEN** the panel requests metrics from a node with running instances and an available exporter
- **THEN** the batch contains node-level samples and per-instance samples keyed by provider id

#### Scenario: Exporter missing reported
- **WHEN** node_exporter is not installed or cannot be reached
- **THEN** the agent reports the exporter unavailable with the reason and basic node stats still respond

#### Scenario: GPU absent has no families
- **WHEN** the node has no GPU
- **THEN** the batch contains no GPU metric families
