# Console Specification

## Purpose

The browser terminal attached to a server: a live, bidirectional console users can type into.

## Requirements

### Requirement: Console endpoint
`GET /servers/{id}/console` SHALL be a bidirectional WebSocket relaying the instance's console, restricted to the server's owner or an administrator. A user who is neither SHALL be refused.

#### Scenario: Console over WebSocket
- **WHEN** the owner opens the console WebSocket and sends input
- **THEN** output from the instance arrives on the same socket

#### Scenario: Stranger cannot open the console
- **WHEN** a user who is neither owner nor admin opens a server's console
- **THEN** the connection is refused

### Requirement: In-browser terminal
The server detail SHALL include a console tab with a terminal attached to the console WebSocket: typed input is sent and instance output is rendered. For VMs, where the console is not interactive yet, the tab shows an explicit placeholder instead of a dead terminal.

#### Scenario: Typing reaches the instance
- **WHEN** the user types in the console tab of a running server
- **THEN** the instance's echo of that input is rendered in the terminal

#### Scenario: VM placeholder
- **WHEN** the user opens the console tab of a VM
- **THEN** the tab shows a placeholder stating the VM console is not available
