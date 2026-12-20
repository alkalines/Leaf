# Proposal

## Why

When a user stops a server while watching its console, the terminal is disposed and replaced with the "Start the server to attach a console" placeholder. The last output disappears even though it was just visible and can still be copied.

## What Changes

- **Keep the terminal mounted when stopped:** the xterm instance stays alive when the server stops; the socket closes and typing stops, but the last output remains visible and copy/download still work.
- **Placeholder only before any output:** a stopped server with no console output in the current view still shows the start placeholder.
- **Fresh output on start:** starting the server again clears the retained terminal before the new connection replays recent output.
- **Tests and docs:** the console component test covers retaining output across a stop, and the console spec and frontend guide describe the behavior.

## Capabilities

### Modified Capabilities

- `console`: the in-browser terminal keeps its last output when the server stops.

## Impact

Frontend `features/servers/console.tsx` and its test; `openspec/specs/console/spec.md`; `docs/agents/frontend.md`. No backend changes.
