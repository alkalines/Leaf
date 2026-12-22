# Spec Delta

## ADDED Requirements

### Requirement: Console direct handoff

The panel SHALL answer a console open with the node's data URL and ticket when the node's data endpoint is reachable and its relay policy allows direct access, and SHALL keep relaying the console itself otherwise.

#### Scenario: Direct console URL handed out

- **WHEN** the owner opens a console on a node whose data endpoint is reachable and whose policy allows direct access
- **THEN** the panel answers the node's data URL with a ticket instead of relaying the bytes

#### Scenario: Relay-only node gets no direct URL

- **WHEN** the node's relay policy is `always`
- **THEN** the panel relays the console and offers no node data URL

### Requirement: Console relay fallback

The panel SHALL relay console and VNC bytes over its own route when the browser cannot reach the node's data endpoint. The panel SHALL connect to the node's data port with its own client certificate, not a browser ticket. The page SHALL fall back without asking the user, with one direct attempt and one relay attempt. A node setting SHALL choose `fallback`, `always`, or `never`.

#### Scenario: Direct fails and the panel relays

- **WHEN** the browser cannot connect to the node's data URL and the node's policy is `fallback`
- **THEN** the console falls back to the panel's route and bytes flow through the panel to the node

#### Scenario: Direct-only node refuses relay

- **WHEN** the node's policy is `never` and the browser cannot reach the data URL
- **THEN** the console fails with a connection error and the panel does not relay it

#### Scenario: Fallback happens without a prompt

- **WHEN** the direct attempt fails
- **THEN** the page opens the panel relay route once without asking the user

#### Scenario: Both paths fail

- **WHEN** the direct attempt and the relay both fail
- **THEN** the page shows a connection error
## MODIFIED Requirements

### Requirement: Console endpoint

`GET /servers/{id}/console` SHALL be a bidirectional WebSocket relaying the instance's console, restricted to the server's owner, an administrator, or a subuser holding websocket connect and console control. A user who has neither SHALL be refused. For VMs the endpoint SHALL relay a VNC session over noVNC, with a VNC password settable by the owner and a configurable keymap.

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
