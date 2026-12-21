## ADDED Requirements

### Requirement: Agent reaches the Wings fork on its API port

The node agent SHALL default its Wings API endpoint to `http://127.0.0.1:8082`, the port the node runtime configures Wings to listen on, and the node compose service SHALL set that endpoint explicitly. Game server provisioning, power, and file calls SHALL reach the Wings fork instead of the panel API.

#### Scenario: Game server provisioning reaches Wings

- **WHEN** the node agent provisions a game server with its default configuration
- **THEN** it sends the Wings API calls to `127.0.0.1:8082` and the panel API does not receive them

#### Scenario: Default endpoint matches the node runtime

- **WHEN** the agent loads its default configuration
- **THEN** `wings_url` is `http://127.0.0.1:8082` and differs from `panel_url`
