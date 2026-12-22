## ADDED Requirements

### Requirement: Console details strip
The Console page SHALL show the server's details as one bordered strip above the console panel. The strip SHALL show live CPU, memory, and disk readings only while the server runs. The console panel header SHALL NOT repeat the server's name or status.

#### Scenario: Running server shows live readings
- **WHEN** a user opens the Console page of a running server
- **THEN** one strip shows the name, status, address, CPU, memory, and disk

#### Scenario: Stopped server omits live readings
- **WHEN** a user opens the Console page of a stopped server
- **THEN** the strip shows the name, status, and address without CPU, memory, or disk entries

#### Scenario: Name and status appear once
- **WHEN** a user opens a server's Console page
- **THEN** the name and status appear in the strip and not in the console panel header
