# Proposal

## Why

After the node agent restarts or the node reboots, the Wings shim no longer knows the game servers the agent created. Wings then fails every power start or restart while syncing the server configuration, with `server does not exist on remote system`. The panel accepts the power request and leaves the server marked as running even though the game server is stopped.

## What Changes

- **Persistent Wings provider state:** the agent stores each game server's spec and shim record on disk and reloads them when it starts, registering every record with the shim before Wings fetches its server list.
- **Configuration updates can restore a server:** a configuration update carries the provider extras used at creation, and the Wings provider registers an unknown server from the update instead of returning not found. This recovers servers whose agent state was lost.
- **Power actions push configuration first:** before a game server power action, the worker sends the server's current configuration to its node so the node can restore state and Wings syncs against the shim.
- **Tests and documentation:** provider tests cover restart persistence and configuration recovery, panel tests cover the configuration push before power, and the agent protocol and server specs describe the behavior.

## Capabilities

### New Capabilities

None. The change fixes behavior in the existing `agent-protocol` and `servers` capabilities.

### Modified Capabilities

- `agent-protocol`: Wings game servers survive an agent restart, configuration updates carry provider extras and restore unknown servers, and the shim serves persisted records on boot.
- `servers`: a game server power action pushes the current configuration before the node powers the server, so a restart after an agent restart or node reboot succeeds.

## Impact

Backend crates `agent-core`, `wings-shim`, `provider-wings`, `domain-nodes`, `agent-client`, `agent-grpc`, `proto`, `app-servers`, and `http-servers`; affected provider, agent, panel, and protocol tests; agent protocol and server specs plus the node runbook. No frontend or billing changes.
