# Spec Delta

## ADDED Requirements

### Requirement: Node-local shim channel

The Wings shim SHALL listen only on loopback or a Unix socket inside the node, authenticate Wings with a unique rotatable node-local credential distinct from panel credentials, and deliver its reports to the panel through the node channel.

#### Scenario: Shim listens locally only

- **WHEN** the shim starts
- **THEN** it binds loopback or a Unix socket and is not reachable off-host

#### Scenario: Unique node-local credential

- **WHEN** Wings authenticates to the shim
- **THEN** it uses a node-local credential generated for that node and distinct from panel credentials

#### Scenario: Reports travel through the node channel

- **WHEN** the shim reports a server, install, backup, transfer, or activity event
- **THEN** the report reaches the panel through the node channel

#### Scenario: Shim receives no panel data

- **WHEN** the shim's data directory and configuration are inspected
- **THEN** they contain no panel data directory or deployment CA

### Requirement: Removal of panel-facing daemon bearer routes

Panel-facing daemon HTTP routes authenticated by a bearer node credential SHALL be removed. Daemon callbacks SHALL arrive over the node channel with acknowledgement and deduplication.

#### Scenario: Old bearer route gone

- **WHEN** a node calls a removed panel-facing daemon route
- **THEN** the panel answers not found

#### Scenario: Callback arrives over the node channel

- **WHEN** the shim reports a callback
- **THEN** it travels over the authenticated node channel

#### Scenario: Replayed callback deduplicated

- **WHEN** the same callback event id arrives twice
- **THEN** the panel applies it once and acknowledges both
