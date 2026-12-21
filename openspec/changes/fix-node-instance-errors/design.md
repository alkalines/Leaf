## Context

A game server creation on the live dev stack failed with `error_reason: instance not found unavailable` and no provider id. The node container runs with host networking. `docker/node-entrypoint.sh` writes Wings' config with `api.port: 8082` and starts Wings and the agent there, but `AgentConfig::default()` set `wings_url` to `http://127.0.0.1:8080`, the same value as `panel_url`. On the host network that address is the published panel API. The agent's `POST /api/servers` therefore hit the panel, which answered `404`; `provider-wings` maps a Wings `404` to `DomainError::not_found("instance")`, the creation progress failure carried `instance not found`, and the panel wrapped it as `instance not found unavailable`.

Separately, the agent encodes a `DomainError` into a gRPC status code and message in `status_from_error` (`backend/crates/node/agent-grpc/src/mapping.rs`), and the panel decodes statuses in `backend/crates/infra/agent-client`. File and backup operations already had dedicated mappers (`file_error`, `backup_error`), while instance calls went through `call`, whose only mapper is `unavailable`, so a `NOT_FOUND` lost its kind and gained a duplicated suffix.

## Decisions

- Set the agent's default `wings_url` to `http://127.0.0.1:8082`, matching `docker/node-entrypoint.sh` and `docs/agents/environment.md`. The node compose service sets `AGENT_WINGS_URL` explicitly so the pairing with the Wings config is visible in one place.
- Add a `leaf-config` test that the default `wings_url` is the Wings port and differs from `panel_url`.
- Add `instance_error` beside `unavailable` in `agent-client`, mirroring `file_error` and `backup_error`. It maps the code back to the same `DomainError` variant the agent encoded: `NOT_FOUND` to `not_found("instance")`, `INVALID_ARGUMENT` to `validation("request", message)`, `ALREADY_EXISTS` and `FAILED_PRECONDITION` to `conflict(message)`, `PERMISSION_DENIED` to `Forbidden`, `UNIMPLEMENTED` to `unsupported(message)`, `RESOURCE_EXHAUSTED` to `TooManyRequests(message)`, and everything else through `unavailable`. The resource name `instance` is fixed by the mapper because `DomainError::NotFound` carries a static resource name.
- Apply `instance_error` to every instance-scoped RPC in `AgentPool`: create, delete, power, stats, console, state, lifecycle, configuration, firewall, bandwidth, VNC, passthrough, and exec calls. Media, storage, and node-level calls keep their current mapping.
- Change `status_from_error` to send `detail` for `DomainError::Unavailable` and `operation` for `DomainError::Unsupported`. The panel wraps those values with the ` unavailable` suffix and `unsupported operation: ` prefix when it rebuilds the error; sending the rendered display string produced `... unavailable unavailable` and `unsupported operation: unsupported operation: ...`.
- No change in `app-servers`: `ProvisioningService::power` already records `error.to_string()` on the server and the power action record, so the corrected domain error reaches the user unchanged.

## Alternatives rejected

- Only rewriting the error text: the first attempt fixed the message while the game server still could not be created because the agent was calling the panel instead of Wings.
- A single generic mapper in `call` for every RPC: it cannot name the missing resource (instance, file, backup, media) and would mislabel node-level media or storage failures as missing instances.
- Changing `DomainError::NotFound` to own a `String`: wider churn across every constructor and match in the workspace for one transport concern.
- Recreating the instance when a power action finds it missing: hides an out-of-band deletion and is a separate product decision.

## Risks

- Panel and agent are built and deployed together from the same image, so the wire message change has no mixed-version window. An older agent paired with the new panel would still produce a duplicated suffix for unavailable errors, but the status code and domain error kind remain correct.
- The WSL2 fallback configures Wings on `127.0.0.1:8080`; anyone running the agent against that setup must set `AGENT_WINGS_URL` to the WSL Wings endpoint. The default now matches the Linux node container, which is the supported path.
- `InvalidArgument` loses the original field name because the wire only carries the agent's display text; the panel names the field `request` and keeps the agent's message as the reason.
