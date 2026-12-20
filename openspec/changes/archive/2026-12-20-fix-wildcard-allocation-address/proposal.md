# Proposal

## Why

A server allocation bound to the wildcard address `0.0.0.0` is displayed as `0.0.0.0:25565` on the Console page. That is the bind address, not a connectable address, and hides the node hostname operators configured.

## What Changes

- **Connectable server allocation address:** server allocation views replace an unspecified allocation IP (`0.0.0.0` or `::`) with the node's hostname, keeping the port unless port display is disabled.
- **Consistent responses:** list, add, and update server allocation responses use the same resolved address.
- **Tests and spec:** a router test covers the wildcard resolution and the server spec describes the behavior.

## Capabilities

### Modified Capabilities

- `servers`: server allocation views show the node hostname when an allocation binds an unspecified IP.

## Impact

Backend `http-servers` allocation handlers and router tests; `openspec/specs/servers/spec.md`. No schema or frontend changes.
