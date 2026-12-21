## MODIFIED Requirements

### Requirement: Wings hosts game servers
For game instances, the agent SHALL manage servers through the Wings fork, and the fork SHALL get its configuration by calling the shim instead of a real panel, so a game server created through the panel is created in Wings and its lifecycle is managed there. The agent SHALL persist each game server's configuration and restore the shim records when it starts, so an agent restart or node reboot does not lose the servers Wings manages.

#### Scenario: Game server created through Wings
- **WHEN** the panel requests creation of a game server on the Wings provider
- **THEN** a server exists in Wings and its state is reported back to the panel

#### Scenario: Wings gets its configuration from the shim
- **WHEN** the Wings fork boots and fetches the servers it manages
- **THEN** it calls the shim and receives the configuration the agent was given over gRPC

#### Scenario: Game server survives an agent restart
- **WHEN** the agent restarts after creating a game server and Wings fetches or syncs the server configuration
- **THEN** the shim answers with the persisted server configuration and Wings accepts the power action

#### Scenario: Game server survives a node reboot
- **WHEN** the node reboots and Wings boots after the agent has started
- **THEN** Wings fetches the persisted server list from the shim and loads the game server

### Requirement: Configuration and install operations
The agent SHALL accept a full instance configuration update (resources, environment, startup, image, allocations, mounts, provider extras, and the egg's process configuration) and apply it to the running instance, and SHALL run an instance's install script on request. Configuration updates SHALL be idempotent and SHALL restore a game server the agent does not know yet from the supplied configuration.

#### Scenario: Configuration applied
- **WHEN** the panel updates a server's memory limit and sends the configuration
- **THEN** the agent applies the new limit to the instance

#### Scenario: Idempotent update
- **WHEN** the same configuration is sent twice
- **THEN** the second application succeeds without changing the instance further

#### Scenario: Configuration restores an unknown game server
- **WHEN** the panel sends a game server's full configuration after the agent lost its state
- **THEN** the agent registers the server with the shim using the supplied extras and the server can be powered again

#### Scenario: Install script runs
- **WHEN** the panel requests an install for a game server
- **THEN** the agent runs the script in the install container and reports the result
