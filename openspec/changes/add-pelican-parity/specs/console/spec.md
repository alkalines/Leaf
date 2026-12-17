# Spec Delta

## ADDED Requirements

### Requirement: Console command submission
A user with console control permission SHALL send one or more console commands to a running server through the server's command endpoint, and the console SHALL display the submitted command and its output. Sending to a server that is not running SHALL fail with 502. Each submission SHALL record an activity event.

#### Scenario: Command appears in console
- **WHEN** the owner submits a command while the console is open
- **THEN** the command appears in the terminal and its output arrives over the console stream

#### Scenario: Command on stopped server
- **WHEN** a command is submitted to a stopped server
- **THEN** the response is 502

#### Scenario: Command logged
- **WHEN** a command is submitted
- **THEN** a console command activity record exists

### Requirement: Console history and sizing
The console SHALL keep the user's recent command history while the page is open and SHALL apply the user's configured row count and font settings. A websocket failure SHALL show an error banner with a path to troubleshooting.

#### Scenario: History recalls previous command
- **WHEN** the user presses the history key in the console
- **THEN** the previously submitted command appears

#### Scenario: Rows preference applied
- **WHEN** the user configured 40 console rows
- **THEN** the terminal opens with 40 rows

#### Scenario: Websocket failure shown
- **WHEN** the console websocket closes unexpectedly
- **THEN** an error banner explains the failure

## MODIFIED Requirements

### Requirement: Console endpoint
`GET /servers/{id}/console` SHALL be a bidirectional WebSocket relaying the instance's console, restricted to the server's owner, an administrator, or a subuser holding websocket connect and console control. A user who has neither SHALL be refused. For VMs the endpoint SHALL relay a VNC session proxied through the panel over noVNC, with a VNC password settable by the owner and a configurable keymap. For other kinds the endpoint SHALL relay the text console as before.

#### Scenario: Console over WebSocket
- **WHEN** the owner opens the console WebSocket and sends input
- **THEN** output from the instance arrives on the same socket

#### Scenario: Stranger cannot open the console
- **WHEN** a user who is neither owner, admin, nor permitted subuser opens a server's console
- **THEN** the connection is refused

#### Scenario: VNC session for a VM
- **WHEN** the owner opens a running VM's console
- **THEN** a noVNC session attaches and keyboard and video flow through it

#### Scenario: VNC password changed
- **WHEN** the owner sets a new VNC password
- **THEN** the next console session requires it

#### Scenario: Subuser without console permission refused
- **WHEN** a subuser without console control opens the console
- **THEN** the connection is refused
