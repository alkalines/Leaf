# Spec Delta

## Purpose

Tracking node and server health and utilization, with alerting and automatic suspension on sustained high CPU.

## ADDED Requirements

### Requirement: Node monitoring
An administrator SHALL read a node's current CPU, memory, disk, load average, and service status, and SHALL list the services running on it. Stale or unreachable nodes SHALL report their last-known readings with the age of the data.

#### Scenario: Node readings read
- **WHEN** an administrator opens a node's monitoring
- **THEN** current CPU, memory, disk, load, and services appear

#### Scenario: Unreachable node shows last-known
- **WHEN** a node stops reporting
- **THEN** the monitoring view shows the last readings with their timestamp

### Requirement: Server load and utilization
An administrator SHALL view per-node server load rankings and per-server utilization history for CPU, RAM, disk, and bandwidth. History SHALL be stored at a configurable interval and SHALL be queryable by time range.

#### Scenario: Load ranking
- **WHEN** an administrator opens the server load view
- **THEN** servers are ranked by current load

#### Scenario: Utilization history query
- **WHEN** an administrator requests a server's CPU history for a day
- **THEN** time-series points at the storage interval are returned

### Requirement: System alerts
The panel SHALL raise alerts for node offline, disk usage threshold, CPU threshold, RAID degradation, and SMART failure, and SHALL list active and past alerts with their severity. Acknowledging an alert SHALL clear it from the active list.

#### Scenario: Disk threshold alert
- **WHEN** a node's disk usage crosses the configured threshold
- **THEN** a disk alert appears in the active list

#### Scenario: Alert acknowledged
- **WHEN** an administrator acknowledges an alert
- **THEN** it moves to the past list with the acknowledging actor

### Requirement: CPU-threshold auto-suspension
A server SHALL carry a CPU threshold percentage and a time window. When its CPU usage stays above the threshold for the window, the panel SHALL suspend the server, notify its owner and the administrator, and record the suspension. Auto-suspension SHALL be enableable and disableable per server.

#### Scenario: Auto-suspend on sustained CPU
- **WHEN** a server's CPU stays above its threshold for the window
- **THEN** the server is suspended, the owner is notified, and the event is recorded

#### Scenario: Warning before suspension
- **WHEN** a server's CPU crosses the threshold but the window has not elapsed
- **THEN** the owner receives a warning notification and no action is taken

#### Scenario: Disabled auto-suspend
- **WHEN** a server has auto-suspension disabled and crosses its threshold
- **THEN** only an alert is raised

### Requirement: Performance graphs
The interface SHALL chart CPU, memory, disk, and bandwidth history per server and per node, and SHALL chart live stats alongside history where both exist.

#### Scenario: Server chart renders history
- **WHEN** the owner opens a server's graphs
- **THEN** CPU, memory, disk, and bandwidth charts render from history
