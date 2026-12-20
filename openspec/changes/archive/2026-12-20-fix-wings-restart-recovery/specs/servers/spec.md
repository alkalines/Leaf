## MODIFIED Requirements

### Requirement: Power actions leave a trace
The system SHALL store a record for every requested power action with the requesting user, the action, and its outcome, so the history of a server's power actions can be read later. A failed action record carries the error. Before a game server power action reaches its node, the worker SHALL send the server's current configuration to that node so the node can restore any missing state and Wings can sync the server.

#### Scenario: Action recorded with outcome
- **WHEN** a power action is requested and completes
- **THEN** its record shows the requesting user, the action, and the completed status

#### Scenario: Failed action carries the error
- **WHEN** a power action fails
- **THEN** its record shows the failed status and the error text

#### Scenario: Restart keeps the server running
- **WHEN** a restart is requested for a running server and the node accepts it
- **THEN** the server stays running and the power action record completes

#### Scenario: Game server restart after agent restart
- **WHEN** the node agent restarted and a restart is requested for a game server
- **THEN** the worker sends the server's configuration to the node before the power call and Wings syncs the server from the shim, so the server restarts
