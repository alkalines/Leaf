# Spec Delta

## Purpose

The browser terminal attached to a server: a live, bidirectional console users can type into.

## ADDED Requirements

### Requirement: Console endpoint
`GET /servers/{id}/console` SHALL be a bidirectional WebSocket relaying the instance's console, restricted to the server's owner or an administrator. A user who is neither SHALL be refused.

#### Scenario: Console over WebSocket
- **WHEN** the owner opens the console WebSocket and sends input
- **THEN** output from the instance arrives on the same socket

#### Scenario: Stranger cannot open the console
- **WHEN** a user who is neither owner nor admin opens a server's console
- **THEN** the connection is refused
