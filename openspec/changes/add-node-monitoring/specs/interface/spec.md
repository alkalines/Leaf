# Spec Delta

## ADDED Requirements

### Requirement: Monitoring chart presentation
The administration Monitoring area and performance graphs SHALL present charts through the shared chart components with units, labeled series, selected range, an empty state when no history exists, and a stale indicator with age for last-known data. Charts SHALL be reachable without a tab bar and SHALL hide GPU sections when no GPU metrics exist.

#### Scenario: Chart shows units and range
- **WHEN** an administrator opens a monitoring chart with stored history
- **THEN** the chart shows its series with units and the selected time range

#### Scenario: Chart empty state
- **WHEN** a chart has no history in the selected range
- **THEN** an empty state explains that no readings exist for the range

#### Scenario: Stale indicator shown
- **WHEN** a node stops reporting and its last-known history is charted
- **THEN** the chart shows a stale indicator with the age of the last reading

#### Scenario: GPU section hidden when unavailable
- **WHEN** a node reports no GPU metrics
- **THEN** no GPU chart or section is rendered for that node
