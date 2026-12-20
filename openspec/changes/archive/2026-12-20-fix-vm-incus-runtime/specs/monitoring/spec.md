# Spec Delta

## ADDED Requirements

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
