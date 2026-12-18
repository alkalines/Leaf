# Spec Delta

## ADDED Requirements

### Requirement: Detailed monitoring screen
The administration area SHALL provide a Monitoring dashboard at `/admin/monitoring`, listed in the Monitoring category for callers with `monitoring view`. It SHALL show fleet and node health with stale age and exporter status, stacked node metric sections, GPU only when present, per-server breakdown, range history charts, and active and past alerts with acknowledgement. Callers without the permission SHALL not see the entry or route, and the screen SHALL NOT use page-level tabs.

#### Scenario: Monitoring navigation gated by permission
- **WHEN** an administrator holding `monitoring view` opens the administration navigation
- **THEN** Monitoring appears in the Monitoring category alongside Operations, and a caller without the permission does not see it

#### Scenario: Fleet overview
- **WHEN** an administrator opens Monitoring
- **THEN** nodes appear with status, stale age, exporter status, current summary, and active alert count

#### Scenario: Node metric sections
- **WHEN** an administrator selects a node
- **THEN** CPU and per-core, memory and swap, load and pressure, disk, network, bond, temperature, filesystem, and per-server breakdown sections render

#### Scenario: GPU section only when available
- **WHEN** the selected node reports GPU metrics
- **THEN** GPU usage and VRAM appear, and the section is absent for a node without GPU metrics

#### Scenario: Stale node shows last-known
- **WHEN** the selected node has stopped reporting
- **THEN** its last-known readings and charts appear with a stale indicator and age

#### Scenario: Time range selection
- **WHEN** an administrator changes the Monitoring time range
- **THEN** charts request and render history for the selected range

#### Scenario: Alerts acknowledged from Monitoring
- **WHEN** an administrator acknowledges an active alert on the Monitoring screen
- **THEN** the alert moves from active to past with the acknowledging actor

#### Scenario: Non-permitted caller kept out
- **WHEN** a caller without `monitoring view` navigates to `/admin/monitoring`
- **THEN** the interface keeps them out of the route

#### Scenario: Monitoring has no tabs
- **WHEN** an administrator opens Monitoring
- **THEN** node metrics, per-server breakdown, and alerts are reachable as stacked sections without a tab bar
