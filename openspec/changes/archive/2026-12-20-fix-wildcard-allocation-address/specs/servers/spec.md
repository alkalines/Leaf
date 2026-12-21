## ADDED Requirements

### Requirement: Server allocation display address
Server allocation views SHALL show the node's hostname instead of an unspecified allocation IP (`0.0.0.0` or `::`), appending the port unless port display is disabled.

#### Scenario: Wildcard allocation shows the node hostname
- **WHEN** a server allocation binds `0.0.0.0` on port `25565` on a node whose hostname is `host.docker.internal`
- **THEN** the server allocation view reports `host.docker.internal:25565`

#### Scenario: Wildcard allocation with hidden port
- **WHEN** a server allocation binding `0.0.0.0` disables port display
- **THEN** the server allocation view reports only the node hostname

#### Scenario: Explicit allocation IP stays unchanged
- **WHEN** a server allocation binds `10.0.0.5` on port `25565`
- **THEN** the server allocation view reports `10.0.0.5:25565`
