## Why

Game server provisioning fails on the dev stack. Two separate faults stack up:

1. The node agent's default Wings endpoint is `http://127.0.0.1:8080`, which in the host-network node container is the panel API, not the Wings fork on `127.0.0.1:8082`. The agent's `POST /api/servers` reaches the panel, the panel answers `404`, and the Wings adapter maps that to a missing instance. The panel's node client then flattens the agent's `NOT_FOUND` status into an unavailable error, so the failure reads as `instance not found unavailable`.
2. Once the call reaches Wings, container creation fails with `bind source path does not exist: /var/lib/pelican/volumes/<uuid>`, then `/etc/pelican/passwd`, and the install container needs `/tmp/pelican/<uuid>`. The node container mounts only the Wings data directory, and as `./data/pelican:/var/lib/pelican`, so Wings creates those host files under the container's mapped path while the host Docker daemon looks for them at the same absolute paths inside the container.
3. Once Wings runs the install script, a Paper egg requires a `USER_AGENT` variable that has a blank default. Server creation ignored egg variable values and never validated required variables, and the container creation dialog did not show egg variables, so the install script exited with `A user agent must be set per the paper api docs`.
4. Vanilla Minecraft installs stall for about ten minutes and then fail with `wings did not start the server in time unavailable`. Docker bridge networks assign IPv6 addresses (`leaf-wings0` and the per-server networks), but container IPv6 egress is not NATed on the host; every curl in the install script waits about 127 seconds for the IPv6 connect timeout before falling back to IPv4. The five curls in the Vanilla script exceed the 300-second provisioning deadline.
5. After switching installs to Docker's default bridge, every install `curl` fails with `Connection reset by peer`, and starting the installed server fails with `failed to bind host port 10.0.0.20:25565/tcp: cannot assign requested address`. The default bridge's forwarded egress is broken on this host, while user-defined bridges work; the dev seed also allocated ports on `10.0.0.20`, which is not an address on the host, so Wings cannot bind it.
6. A running game server's console opens blank even though Wings has the log lines. Wings only streams live output after websocket auth; the client must ask for buffered logs with a `send logs` event, which the Wings console client never sent.

## What Changes

- Default the agent's `wings_url` to `http://127.0.0.1:8082`, the port the node runtime configures Wings to listen on, and set the same value explicitly in the node compose service.
- Mount the host `/var/lib/pelican`, `/etc/pelican`, and `/tmp/pelican` directories at the same absolute paths inside the node container so every host Docker bind mount Wings creates resolves.
- Accept initial `egg_variables` on server creation, resolve and validate every egg variable against its rules, reject a blank required variable with a validation error naming it, and show the selected egg's editable variables in the container creation dialog.
- Run Wings install containers on a dedicated IPv4-only user-defined bridge (`leaf-install`) and seed real-node dev allocations on the host's IPv4 address (`LEAF_NODE_IP` override) so Docker can bind the game server's host port. Rewrite the generated Wings config on every node start so the change applies to an existing host `/etc/pelican` directory.
- Ask the Wings websocket for its buffered logs after authentication so the panel console shows recent output immediately.
- The node agent sends the bare detail for unavailable statuses and the bare operation name for unsupported statuses, so the panel's re-wrapping does not duplicate `unavailable` or `unsupported operation`.
- The panel's node client maps instance operation statuses back to the domain error their code names: not found, validation, conflict, forbidden, unsupported, too many requests, and unavailable.
- A power action against a missing instance records `instance not found` on the server and on its power action record.
- Regression tests in `leaf-config`, `agent-grpc`, `agent-client`, and `app-servers`.

## Out of Scope

- Recreating a missing instance from a power action.
- Error mapping for media, storage, network, and node-level calls.
- Frontend changes: the interface already renders the recorded failure reason.
- Changing the WSL2 fallback, where Wings keeps its own configured port and host data directory.
