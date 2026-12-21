# Spec Delta

## ADDED Requirements

### Requirement: VM serial console and stable VNC sessions

A VM's VNC session SHALL use one stable password across the session-open call and the websocket proxy, persisting a generated password on the instance. A VM's Serial console SHALL relay the instance's real console over the panel and agent WebSockets, and terminal resize SHALL reach the instance.

#### Scenario: VNC session and proxy share a password

- **WHEN** the owner opens a running VM's VNC session and the panel proxy attaches to it
- **THEN** both use the same password and noVNC authenticates instead of showing a blank console

#### Scenario: VM serial console shows instance output

- **WHEN** the owner switches a running VM to Serial and the instance prints to its console
- **THEN** the output appears in the terminal and typed input reaches the instance

#### Scenario: VM serial console resize

- **WHEN** the terminal fits or the window resizes while a VM serial console is open
- **THEN** the panel sends the new columns and rows and the instance receives a window-resize control frame
