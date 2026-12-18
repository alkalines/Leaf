# Spec Delta

## MODIFIED Requirements

### Requirement: In-browser terminal
The server detail SHALL present the console on the server's Console page at the server index, with a terminal attached to the console WebSocket: typed input is sent and instance output is rendered. For VMs the page SHALL default to the noVNC client attached to the VNC session instead of a placeholder and SHALL offer a corner switch between VNC and the serial console, where the serial console attaches the terminal to the console WebSocket. The keymap SHALL follow the server's configuration.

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
