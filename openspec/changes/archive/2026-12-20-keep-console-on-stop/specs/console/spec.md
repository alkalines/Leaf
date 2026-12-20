## ADDED Requirements

### Requirement: Console output retained when the server stops
The console terminal SHALL keep its last output visible when the server stops, hiding the start placeholder and command input until the server starts again.

#### Scenario: Server stops with output
- **WHEN** a running server's console has received output and the server stops
- **THEN** the terminal keeps the last output visible without the start placeholder and the command input is hidden until the server starts again

#### Scenario: Server starts again after a stop
- **WHEN** the user starts a server whose console kept its last output
- **THEN** the terminal clears before the new connection replays recent output and accepts commands again
