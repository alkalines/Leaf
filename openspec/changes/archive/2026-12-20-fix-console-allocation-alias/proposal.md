# Proposal

## Why

The Console page shows the primary allocation's raw bound address even when the allocation has an operator alias. The allocations list and node allocation table already show the alias first, so the Console page disagrees with the rest of the interface.

## What Changes

- **Alias-aware Console address:** the Console page shows the primary allocation's alias followed by the bound address when an alias is set, and the bound address alone otherwise.
- **Shared address label helper:** the allocations list, node allocation table, and Console page use one helper for the alias-aware label.
- **Tests and spec:** a Console page test covers the alias display, and the console spec describes the behavior.

## Capabilities

### Modified Capabilities

- `console`: the Console page shows the primary allocation's alias when one is set.

## Impact

Frontend `features/servers/detail/console-page.tsx`, `features/servers/detail/allocations.tsx`, `components/admin/node-detail.tsx`, a shared address helper, and the server screen test; `openspec/specs/console/spec.md`. No backend changes.
