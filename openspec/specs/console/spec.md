# Console Specification

## Purpose

The browser terminal attached to a server: a live, bidirectional console users can type into.

## Requirements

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

### Requirement: In-browser terminal
The server detail SHALL present the console on the Console page at the server index, filling the available page width and height, with a details grid, the power actions in the page header, and a console panel attached to the console WebSocket and noVNC for VMs with a VNC/Serial switch. The page SHALL replay recent output when a console connects, support command submission with in-page history, apply console row and font preferences, show socket errors, and copy or download the output.

#### Scenario: Typing reaches the instance
- **WHEN** the user types in the Console page of a running server
- **THEN** the instance's echo of that input is rendered in the terminal

#### Scenario: VM console renders video
- **WHEN** the user opens the Console page of a running VM
- **THEN** the VM's graphical console renders through noVNC and input reaches it

#### Scenario: VM serial console switch
- **WHEN** the user switches a VM's Console page from VNC to Serial
- **THEN** the terminal attaches to the console WebSocket and typed input reaches it

#### Scenario: VM placeholder
- **WHEN** the user opens the Console page of a VM whose console cannot be attached (not running or unsupported)
- **THEN** the page shows a placeholder stating the VM console is not available

#### Scenario: Container console at the server index
- **WHEN** the user opens a container's server index
- **THEN** the terminal is attached to the console WebSocket

#### Scenario: Console fills the server page
- **WHEN** the user opens the Console page of a running server
- **THEN** the terminal fills the available page width and height and grows with the window

#### Scenario: Console page shows the server details
- **WHEN** the user opens a server's Console page
- **THEN** the page shows the server's name, status, primary address, and its own live CPU, memory, and disk readings from the instance stats stream above the console panel, with the power actions in the page header

#### Scenario: Console output copied or downloaded
- **WHEN** the console has received output and the user copies or downloads it
- **THEN** the clipboard holds the console output and the download saves the same text as a log file

#### Scenario: Console keeps recent output across a reload
- **WHEN** a console has received output and the user reloads the page or opens the console again
- **THEN** the new connection shows the recent output before the live stream continues

#### Scenario: Command history and preferences
- **WHEN** the user submits a command and opens the Console page with configured rows
- **THEN** the command appears in the console, history recalls it, and the terminal opens with the configured rows

#### Scenario: Console socket failure shown
- **WHEN** the console WebSocket closes unexpectedly
- **THEN** an error banner explains the failure with a troubleshooting link

### Requirement: VNC keymap
An administrator or the owner SHALL set a server's VNC keymap to a value from the node-supported keymap list, and SHALL read the current value. An unsupported keymap SHALL be rejected with 422. The keymap SHALL be stored on the server and SHALL be applied to every VNC session opened for it.

#### Scenario: Keymap set
- **WHEN** the owner sets the keymap to `en-us`
- **THEN** the server reports the keymap and later sessions use it

#### Scenario: Unsupported keymap rejected
- **WHEN** the owner sets a keymap not in the node's list
- **THEN** the response is 422

#### Scenario: Keymap applied to session
- **WHEN** a VNC session opens on a server with keymap `de-de`
- **THEN** the session is configured with `de-de`

### Requirement: VNC password
An administrator or the owner SHALL set and reset a server's VNC password. The password SHALL be stored encrypted and never returned by reads, and a new password SHALL apply to every later VNC session.

#### Scenario: VNC password stored encrypted
- **WHEN** a VNC password is set and the server is read
- **THEN** the password is not present in the response

#### Scenario: Console session recorded
- **WHEN** a VNC session opens for a server
- **THEN** the console session record carries the server, start time, duration, and port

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

### Requirement: VM serial console and stable VNC sessions

A VM's VNC session SHALL use one stable password across the session-open call and the tunnel attachment, persisting a generated password on the instance. A VM's Serial console SHALL relay the instance's real console through the panel and node tunnel, and terminal resize SHALL reach the instance.

#### Scenario: VNC session and proxy share a password

- **WHEN** the owner opens a running VM's VNC session and the panel attaches through the node tunnel
- **THEN** both use the same password and noVNC authenticates instead of showing a blank console

#### Scenario: VM serial console shows instance output

- **WHEN** the owner switches a running VM to Serial and the instance prints to its console
- **THEN** the output appears in the terminal and typed input reaches the instance

#### Scenario: VM serial console resize

- **WHEN** the terminal fits or the window resizes while a VM serial console is open
- **THEN** the panel sends the new columns and rows and the instance receives a window-resize control frame

### Requirement: Console output retained when the server stops
The console terminal SHALL keep its last output visible when the server stops, hiding the start placeholder and command input until the server starts again.

#### Scenario: Server stops with output
- **WHEN** a running server's console has received output and the server stops
- **THEN** the terminal keeps the last output visible without the start placeholder and the command input is hidden until the server starts again

#### Scenario: Server starts again after a stop
- **WHEN** the user starts a server whose console kept its last output
- **THEN** the terminal clears before the new connection replays recent output and accepts commands again

### Requirement: Console page shows the primary allocation alias
The Console page SHALL show the primary allocation's alias as the address host with the port when an alias is set, and the resolved bound address alone when it is not.

#### Scenario: Primary allocation with alias
- **WHEN** the user opens the Console page of a server whose primary allocation has alias `play.example.com` on port `25566`
- **THEN** the Address detail shows `play.example.com:25566`

#### Scenario: Primary allocation without alias
- **WHEN** the user opens the Console page of a server whose primary allocation has no alias
- **THEN** the Address detail shows the resolved bound address

### Requirement: VNC session response returns a scoped capability

Opening a VNC session SHALL return the node's authenticated VNC endpoint, a short-lived single-use capability, and its expiry, and SHALL NOT return the node-side VNC password. The browser SHALL connect directly to the node's VNC endpoint with the capability; the node SHALL verify the capability with public material only and consult the panel for login and permission checks. VNC bytes SHALL NOT traverse the panel.

#### Scenario: Response carries endpoint and capability

- **WHEN** the owner opens a VM's VNC session
- **THEN** the response contains the node endpoint, a short-lived single-use capability, and its expiry, and no node-side VNC password

#### Scenario: Browser connects directly to the node

- **WHEN** noVNC connects for a VNC session
- **THEN** it connects to the node's VNC endpoint with the capability and the node bridges to the VM's loopback VNC socket

#### Scenario: Revoked or expired capability refused

- **WHEN** a VNC capability is used after it expires, is reused, or is revoked
- **THEN** the node refuses the connection

### Requirement: Node VNC endpoint requires a capability

QEMU VNC, RFB, and QMP SHALL bind loopback only. The node SHALL expose VNC to users only through an authenticated endpoint that requires a valid panel-issued capability and closes active sessions when the panel reports a permission or credential change. No unauthenticated VNC listener SHALL be reachable.

#### Scenario: QEMU VNC binds loopback

- **WHEN** a VM starts with VNC enabled
- **THEN** its VNC websocket, RFB, and QMP sockets bind loopback only

#### Scenario: Unauthenticated node VNC connection refused

- **WHEN** a client connects to the node's VNC endpoint without a valid capability
- **THEN** the connection is refused before any VNC bytes are relayed

#### Scenario: Authenticated endpoint carries VNC bytes

- **WHEN** a client connects to the node's VNC endpoint with a valid capability
- **THEN** the node attaches to the VM's loopback VNC socket and relays RFB bytes directly to the client

### Requirement: Console frames use the tunnel

Console input, output, and resize frames SHALL travel on the unified node tunnel with bounded flow control, cancellation, and revocation.

#### Scenario: Console frames use the tunnel

- **WHEN** a user types into a server console
- **THEN** the input and output frames travel on the node tunnel

#### Scenario: Closing the browser cancels the stream

- **WHEN** the browser closes a console session
- **THEN** the panel cancels the node stream and the node detaches the local console

#### Scenario: Closing the browser ends a VNC session

- **WHEN** the browser closes a VNC session
- **THEN** the node closes the matching VNC session and releases the local attachment
