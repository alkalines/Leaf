# Spec Delta

## Purpose

Monthly transfer accounting and network speed limits for servers.

## ADDED Requirements

### Requirement: Monthly bandwidth limits
Each server SHALL have a monthly bandwidth limit and SHALL track used bandwidth for the current billing month. Usage SHALL be reported to the owner and administrator with the limit and percentage used. An administrator SHALL reset a server's bandwidth usage.

#### Scenario: Usage reported
- **WHEN** the owner reads a server's bandwidth
- **THEN** the used and limit amounts appear for the current month

#### Scenario: Reset usage
- **WHEN** an administrator resets a server's bandwidth
- **THEN** used bandwidth reads zero for the current month

#### Scenario: Month rollover
- **WHEN** a new month begins
- **THEN** the previous month's usage remains readable and the current month starts at zero

### Requirement: Bandwidth overuse
When a server's usage reaches its limit, the server SHALL be marked bandwidth-suspended and its network SHALL be suspended. The owner SHALL be notified. Unsuspending SHALL restore network access.

#### Scenario: Overuse suspends network
- **WHEN** a server reaches its monthly limit
- **THEN** the server's network is suspended and the server reports bandwidth suspension

#### Scenario: Unsuspend restores network
- **WHEN** an administrator or the owner unsuspends the network
- **THEN** the server's network is restored

### Requirement: Network speed caps
An administrator SHALL set upload and download speed caps on a server, and SHALL set the network interface speed. A cap of zero SHALL mean unlimited. Invalid caps SHALL be rejected.

#### Scenario: Speed cap applied
- **WHEN** an administrator sets a 100 Mbps cap
- **THEN** the node applies the cap and the server reports it

#### Scenario: Zero means unlimited
- **WHEN** an administrator sets the cap to zero
- **THEN** the server reports unlimited speed

### Requirement: Bandwidth usage history
The panel SHALL expose per-server and per-node bandwidth usage history suitable for charting and SHALL record overuse suspension events in the activity log.

#### Scenario: Usage chart data
- **WHEN** the owner requests bandwidth history
- **THEN** time-series points for the month are returned

#### Scenario: Overuse logged
- **WHEN** a server is suspended for overuse
- **THEN** a bandwidth overuse activity record exists
