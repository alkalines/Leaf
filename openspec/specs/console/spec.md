# Console Specification

## Purpose

The browser terminal attached to a server: a live, bidirectional console users can type into.

## Requirements

### Requirement: Console endpoint
`GET /servers/{id}/console` SHALL be a bidirectional WebSocket relaying the instance's console, restricted to the server's owner or an administrator. A user who is neither SHALL be refused. For VMs the endpoint SHALL relay a VNC session proxied through the panel over noVNC, with a VNC password settable by the owner and a configurable keymap. For other kinds the endpoint SHALL relay the text console as before.

#### Scenario: Console over WebSocket
- **WHEN** the owner opens the console WebSocket and sends input
- **THEN** output from the instance arrives on the same socket

#### Scenario: Stranger cannot open the console
- **WHEN** a user who is neither owner nor admin opens a server's console
- **THEN** the connection is refused

#### Scenario: VNC session for a VM
- **WHEN** the owner opens a running VM's console
- **THEN** a noVNC session attaches and keyboard and video flow through it

#### Scenario: VNC password changed
- **WHEN** the owner sets a new VNC password
- **THEN** the next console session requires it

### Requirement: In-browser terminal
The server detail SHALL include a console tab with a terminal attached to the console WebSocket: typed input is sent and instance output is rendered. For VMs the tab SHALL attach the noVNC client to the VNC session instead of a placeholder. The keymap SHALL follow the server's configuration.

#### Scenario: Typing reaches the instance
- **WHEN** the user types in the console tab of a running server
- **THEN** the instance's echo of that input is rendered in the terminal

#### Scenario: VM console renders video
- **WHEN** the user opens the console tab of a running VM
- **THEN** the VM's graphical console renders and input reaches it

#### Scenario: VM placeholder
- **WHEN** the user opens the console tab of a VM whose console cannot be attached (not running or unsupported)
- **THEN** the tab shows a placeholder stating the VM console is not available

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

