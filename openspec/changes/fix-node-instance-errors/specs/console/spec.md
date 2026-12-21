## ADDED Requirements

### Requirement: Console opens with the fork's buffered logs

Opening a game server's console SHALL ask the node's Wings fork for its buffered log lines after authenticating and SHALL display them before live output, so a server that was already running does not open to a blank console.

#### Scenario: Already-running server shows its recent output

- **WHEN** the user opens the console of a running game server that has produced output
- **THEN** the console requests `send logs` from the Wings websocket and displays the returned log lines
