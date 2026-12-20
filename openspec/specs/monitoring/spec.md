# Monitoring Specification

## Purpose

Tracking node and server health and utilization, with alerting and automatic suspension on sustained high CPU.

## Requirements

### Requirement: Node monitoring
An administrator SHALL read a node's current CPU, memory, disk, load average, and service status, and SHALL list the services running on it. Stale or unreachable nodes SHALL report their last-known readings with the age of the data. A node whose RAM or disk usage crosses its configured threshold SHALL be locked against new server creation.

#### Scenario: Node readings read
- **WHEN** an administrator opens a node's monitoring
- **THEN** current CPU, memory, disk, load, and services appear

#### Scenario: Unreachable node shows last-known
- **WHEN** a node stops reporting
- **THEN** the monitoring view shows the last readings with their timestamp

#### Scenario: Node locked on RAM threshold
- **WHEN** a node's RAM usage crosses the configured threshold
- **THEN** the node is locked and refuses new server creation until usage drops below the threshold

### Requirement: Server load and utilization
An administrator SHALL view per-node server load rankings and per-server utilization history for CPU, RAM, disk, and bandwidth. History SHALL be stored at a configurable interval and SHALL be queryable by time range. A server's CPU, RAM, and disk alert thresholds SHALL be configurable and an exceeding sample SHALL be recorded as a system alert.

#### Scenario: Load ranking
- **WHEN** an administrator opens the server load view
- **THEN** servers are ranked by current load

#### Scenario: Utilization history query
- **WHEN** an administrator requests a server's CPU history for a day
- **THEN** time-series points at the storage interval are returned

#### Scenario: Utilization alert recorded
- **WHEN** a server sample exceeds its configured RAM threshold
- **THEN** a system alert record is written with the server and reading

### Requirement: System alerts
The panel SHALL raise alerts for node offline, disk usage threshold, CPU threshold, RAM threshold, RAID degradation, and SMART failure, and SHALL list active and past alerts with their severity. Acknowledging an alert SHALL clear it from the active list.

#### Scenario: Disk threshold alert
- **WHEN** a node's disk usage crosses the configured threshold
- **THEN** a disk alert appears in the active list

#### Scenario: Alert acknowledged
- **WHEN** an administrator acknowledges an alert
- **THEN** it moves to the past list with the acknowledging actor

### Requirement: CPU-threshold auto-suspension
A server SHALL carry a CPU threshold percentage, a time window, and whether crossing it alerts or suspends. The threshold SHALL be between 1 and 100, the window SHALL be a positive multiple of five minutes, and at least one action SHALL be selected when the threshold is enabled. Sustained CPU above the threshold for the window SHALL trigger the configured action and record the event.

#### Scenario: Auto-suspend on sustained CPU
- **WHEN** a server's CPU stays above its threshold for the window with suspend selected
- **THEN** the server is suspended, the owner is notified, and the event is recorded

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
The interface SHALL chart CPU, memory, disk, and bandwidth history per server and per node, and SHALL chart live stats alongside history where both exist.

#### Scenario: Server chart renders history
- **WHEN** the owner opens a server's graphs
- **THEN** CPU, memory, disk, and bandwidth charts render from history

### Requirement: Live server stats

The server detail SHALL show live CPU, memory, disk, and network usage read from the instance provider, and the sidebar, Console page, and Monitoring page SHALL share those readings. The provider SHALL read Incus instance state for Incus-backed servers and SHALL report unavailable counters as zero rather than fabricating readings.

#### Scenario: Sidebar and Monitoring share live readings

- **WHEN** the owner opens a running Incus VM and then opens Monitoring
- **THEN** the sidebar tiles and Monitoring page show the same latest CPU, memory, disk, and network readings from the instance provider

#### Scenario: Live readings refresh

- **WHEN** the node reports a newer reading for a running server
- **THEN** the sidebar and Monitoring page update without a page reload

#### Scenario: Stopped server has no fabricated readings

- **WHEN** the server is stopped or the node reports no usage
- **THEN** the interface shows the stopped state and does not invent nonzero usage
