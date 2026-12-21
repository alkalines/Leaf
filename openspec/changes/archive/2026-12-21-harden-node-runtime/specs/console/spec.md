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
