# Proposal

## Why

An allocation alias is meant to replace the IP in the displayed address, the way Pelican shows `alias:port`. The panel currently renders the alias followed by the bound address in parentheses, which keeps the raw node hostname visible instead of using the alias as the address.

## What Changes

- **Alias replaces the bind host:** server allocation labels show `alias:port` when an alias is set and the port is shown, and the alias alone when the port is hidden. Allocations without an alias keep the resolved address.
- **Shared across the interface:** the Console page, the server Network allocations table, and the node allocation table use the same label.
- **Tests and specs:** the Console and Network tests assert the new label, and the console and server specs describe it.

## Capabilities

### Modified Capabilities

- `console`: the Console Address detail shows the primary allocation alias as the host with the port.
- `servers`: server allocation alias editing shows the alias as the host with the port.

## Impact

Frontend `lib/allocation.ts`, its callers and tests; `openspec/specs/console/spec.md` and `openspec/specs/servers/spec.md`. No backend changes.
