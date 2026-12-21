## Why

Game server provisioning fails with the recorded reason `instance not found unavailable`. The node agent's default Wings endpoint is `http://127.0.0.1:8080`, which in the host-network node container is the panel API, not the Wings fork on `127.0.0.1:8082`. The agent's `POST /api/servers` reaches the panel, the panel answers `404`, and the Wings adapter maps that to a missing instance. The panel's node client then flattens the agent's `NOT_FOUND` status into an unavailable error, so the failure reads as `instance not found unavailable` instead of naming the misdirected Wings call.

## What Changes

- Default the agent's `wings_url` to `http://127.0.0.1:8082`, the port the node runtime configures Wings to listen on, and set the same value explicitly in the node compose service.
- The node agent sends the bare detail for unavailable statuses and the bare operation name for unsupported statuses, so the panel's re-wrapping does not duplicate `unavailable` or `unsupported operation`.
- The panel's node client maps instance operation statuses back to the domain error their code names: not found, validation, conflict, forbidden, unsupported, too many requests, and unavailable.
- A power action against a missing instance records `instance not found` on the server and on its power action record.
- Regression tests in `leaf-config`, `agent-grpc`, `agent-client`, and `app-servers`.

## Out of Scope

- Recreating a missing instance from a power action.
- Error mapping for media, storage, network, and node-level calls.
- Frontend changes: the interface already renders the recorded failure reason.
- Changing the WSL2 fallback, where Wings keeps its own configured port.
