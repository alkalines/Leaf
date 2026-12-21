# Design

## Root cause

`WingsProvider` keeps its server map in memory and publishes each `ServerRecord` to the in-process `wings-shim`. Both are lost when the agent process restarts. Wings is a separate process: it keeps the server it loaded, but on the next power start or restart it calls the shim for the server configuration and receives `404`, so Wings refuses the power action. If the node reboots, Wings boots against an empty shim and never loads the game server at all. The panel's power job only calls the node power RPC, so the agent never gets a chance to republish the configuration.

## Provider state persistence

`WingsProvider` writes a JSON state file under its data directory, next to the server directories. The file holds the map of server uuid to `ServerState` (`InstanceSpec`, `ServerRecord`, and install logs). Every mutation of the map writes the file atomically through a temporary file and rename. `WingsProvider::new` and `with_data_directory` load the file, insert the states into the provider map, and call `shim.put` for each record. The shim listener starts after the provider is built, so Wings' boot-time `GET /api/remote/servers` sees the restored records.

An unreadable or invalid state file is ignored with a warning rather than stopping the agent. The panel remains the source of truth; the state file is the node's local cache.

## Configuration recovery

`InstanceConfiguration` gains a provider `extras` map, matching the extras sent on create. The panel builds the extras with one shared helper used by both provisioning and configuration updates, including the server name, install script, invocation, environment, process configuration, primary address, and skip-install-scripts flag.

`WingsProvider::update_config` uses the incoming extras when present, falling back to the existing spec's extras. When the provider does not know the server, it builds a new `ServerState` from the update instead of returning not found, publishes the record to the shim, persists the state, and calls Wings' sync endpoint. When the state already matches, the update stays a no-op.

The worker's power job applies a game server's configuration through the existing configurator before calling the node power RPC. With persisted state this is an idempotent no-op on the normal path; after state loss it restores the shim record before Wings processes the power action.

## Tradeoffs

- The state file is a node-local cache, not the source of truth. A stale file can be overwritten by the next configuration update; a deleted file is rebuilt from a configuration update when Wings still knows the server.
- The state file lives inside the data directory; server directory size measurement only walks each server's own uuid directory, so the cache file does not affect usage.
- A full node reboot with a missing state file still requires a server install to make Wings learn a server it never loaded; persistence makes that path unnecessary on normal restarts.
