# Proposal

## Why

A server allocation can only receive an alias when an administrator creates the allocation. Once the allocation exists, the server's Network page offers only Make primary and Release, so an operator cannot set or change the alias used by the server pages. The update endpoint also cannot clear an alias because a blank value is ignored.

## What Changes

- **Edit alias on the server Network page:** an allocation row action opens a form to set the alias, and saving updates the allocation through the existing server allocation update endpoint.
- **Blank clears the alias:** the update endpoint trims the alias and clears it when the submitted value is blank.
- **Tests and spec:** a server network test covers editing the alias and seeing the alias label update, a router test covers trimming and clearing, and the server spec describes the behavior.

## Capabilities

### Modified Capabilities

- `servers`: server allocations can edit their alias from the Network page, and a blank alias clears it.

## Impact

Backend `http-servers` update handler and router test; frontend `features/servers/detail/allocations.tsx`, its tests, and node detail test fixtures; `openspec/specs/servers/spec.md`.
