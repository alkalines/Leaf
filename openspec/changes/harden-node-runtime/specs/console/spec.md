# Spec Delta

## MODIFIED Requirements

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

## ADDED Requirements

### Requirement: VNC session response hides the node endpoint

Opening a VNC session SHALL return a session handle and capability rather than a node host, port, websocket path, or node-side password to the browser. The panel SHALL connect to the node through the tunnel and SHALL NOT expose the node's VNC address.

#### Scenario: Response omits the node endpoint

- **WHEN** the owner opens a VM's VNC session
- **THEN** the response contains a session handle and expiry and no node host or port

#### Scenario: Browser connects only to the panel

- **WHEN** noVNC connects for a VNC session
- **THEN** it connects to the panel and the panel relays bytes over the node tunnel

#### Scenario: Revoked handle refused

- **WHEN** a VNC session handle is used after it expires or is revoked
- **THEN** the panel refuses the connection

### Requirement: No direct node VNC listener

QEMU VNC SHALL bind loopback only and the node SHALL accept VNC only through the authenticated node tunnel. No browser or panel WebSocket SHALL connect directly to a node VNC port.

#### Scenario: QEMU VNC binds loopback

- **WHEN** a VM starts with VNC enabled
- **THEN** its VNC websocket, RFB, and QMP sockets bind loopback only

#### Scenario: Direct node VNC connection refused

- **WHEN** a client tries to connect to the node's VNC port from outside the host
- **THEN** the connection is refused

#### Scenario: Tunnel carries VNC bytes

- **WHEN** the panel opens a VNC tunnel stream for a VM
- **THEN** the node attaches to the VM's loopback VNC socket and relays RFB bytes

### Requirement: Console and VNC frames use the tunnel

Console input, output, resize, and VNC frames SHALL travel on the unified node tunnel with bounded flow control, cancellation, and revocation.

#### Scenario: Console frames use the tunnel

- **WHEN** a user types into a server console
- **THEN** the input and output frames travel on the node tunnel

#### Scenario: Closing the browser cancels the stream

- **WHEN** the browser closes a console or VNC session
- **THEN** the panel cancels the node stream and the node detaches the local console
