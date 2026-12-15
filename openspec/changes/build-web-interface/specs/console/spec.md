# Spec Delta

## Purpose

The browser terminal attached to a server: a live, bidirectional console users can type into.

## ADDED Requirements

### Requirement: In-browser terminal
The server detail SHALL include a console tab with a terminal attached to the console WebSocket: typed input is sent and instance output is rendered. For VMs, where the console is not interactive yet, the tab shows an explicit placeholder instead of a dead terminal.

#### Scenario: Typing reaches the instance
- **WHEN** the user types in the console tab of a running server
- **THEN** the instance's echo of that input is rendered in the terminal

#### Scenario: VM placeholder
- **WHEN** the user opens the console tab of a VM
- **THEN** the tab shows a placeholder stating the VM console is not available
