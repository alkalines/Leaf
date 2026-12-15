# Spec Delta

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## ADDED Requirements

### Requirement: Server endpoints
`GET /servers` SHALL list the caller's servers (administrators see all and may filter by owner); create, read, update, and delete follow the resource conventions of the API, with creation and deletion returning 202 in the provisioning/deleting state.

#### Scenario: Owner sees only their servers
- **WHEN** two users each own a server and one lists servers
- **THEN** only that user's server appears

### Requirement: Power actions over HTTP
`POST /servers/{id}/power-actions` SHALL enqueue start, stop, restart, or kill and return 202; `GET /servers/{id}/power-actions` SHALL return the history.

#### Scenario: Power action accepted
- **WHEN** a valid action is posted for the caller's server
- **THEN** the response is 202 and the action appears in the history

#### Scenario: Invalid action rejected
- **WHEN** an action outside the set is posted
- **THEN** the response is 422 problem+json

### Requirement: Live stats endpoint
`GET /servers/{id}/stats/stream` SHALL stream instance stats over WebSocket, restricted to the server's owner or an administrator.

#### Scenario: Owner receives stats
- **WHEN** the owner opens a server's stats stream
- **THEN** stats messages keep arriving while it is open

#### Scenario: Stranger cannot stream
- **WHEN** a user who is neither owner nor admin opens a server's stats stream
- **THEN** the connection is refused
