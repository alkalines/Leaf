# Design

## Context

See `proposal.md` for motivation. Relevant current state:

- `Node` stores an encrypted short-lived credential (`credential_ciphertext`, `credential_expires_at`) and a one-time enrollment token (`enrollment_token_*`). `NodeService` issues both, renders a deployment command, and pushes desired configuration on registration.
- The panel reaches a node through `AgentPool` over mTLS: the panel presents its client certificate from the deployment CA and verifies the node certificate against the node name (`server_name = node.name()`). The node verifies the panel client certificate against `ca.pem`.
- The node agent loads `AgentConfig` from `AGENT_` environment variables and `agent.yml`, requires `{pki_dir}/{node_id}.pem` and `{pki_dir}/{node_id}-key.pem`, and starts its control listener. The panel pushes desired configuration via the `node.configure` action; the agent has no initial configuration fetch.
- The dev stack seeds a node and allocations in SQL; `just e2e` drops and recreates the dev `leaf` database, leaving its node, IP group, and storage pool behind.
- Pelican/Pterodactyl generate a node `config.yml` containing `uuid`, `token_id`, `token`, and `remote`; Wings uses `token_id.token` to authenticate to the panel and the panel uses the same token to authenticate to Wings. A node is not configured until the administrator saves that file on the node.

## Goals / Non-Goals

**Goals:**

- Fresh panel and dev/e2e start with no nodes, IP groups, storage pools, or allocations.
- One generated `config.yml` per node, containing the identity, long-lived token pair, panel URL, CA certificate, and the node's local control bind/PKI directory.
- The node agent bootstraps from `config.yml`: enrolls its certificate with the panel, verifies the panel CA, serves mTLS, fetches and applies its desired configuration, and uses the same token pair for Wings/shim and panel-facing calls.
- Keep the existing HTTP route and DTO shapes so the generated frontend client does not need an API schema change; the existing configuration/deployment/rotate routes carry the new semantics.

**Non-Goals:**

- Replacing mTLS on the panel-to-node control endpoint. The repository requires mTLS for panel ↔ agent traffic; the node token is the bootstrap and node-to-panel credential, and the CA pins the panel identity.
- Per-node daemon overrides in `config.yml` (provider, Wings URL, shim bind, firewall and UPnP settings stay environment/`agent.yml` overrides).
- Automatic config file reload without a node restart (Pelican also requires restarting Wings after editing `config.yml`).
- Rotating the panel CA or node certificate automatically.

## Decisions

**The node token id is the node id; the secret is a long-lived random token.** The existing node-agent and remote routes already accept `Bearer <token_id>.<secret>` where `token_id` can be a node id, so no new lookup column or migration is needed. The secret replaces the short-lived read credential; expiry is removed and rotation replaces both token id and secret (token id remains the node id, rotation invalidates the old secret). The DB column `nodes.credential_ciphertext` continues to hold the encrypted secret (mapped to `token_ciphertext` in the entity) and the old expiry/enrollment columns are left unused to avoid a risky schema migration; a later cleanup migration can drop them.

**`config.yml` is rendered by the panel and copied to the node.** The file carries `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind` (`0.0.0.0:<node port>`), and `system.pki_dir` (`/etc/leaf/pki`). The agent reads the same shape; environment variables (`AGENT_CONFIG_PATH`, `AGENT_PKI_DIR`, `AGENT_BIND`, `AGENT_PROVIDER`, `AGENT_WINGS_URL`, etc.) override local daemon settings but not the identity/token/remote/CA. The panel's admin configuration endpoint keeps its existing DTO; the deployment endpoint's `command` field carries the rendered `config.yml`, and the UI labels it as the configuration file.

**The agent enrolls with its node token.** On startup, if `{pki_dir}/node.pem` and `{pki_dir}/node-key.pem` are absent, the agent generates a key pair and CSR, posts `{csr_pem}` with `token: <token_id>.<token>` to the existing `POST /api/v1/nodes/{id}/enroll`, checks that the returned CA equals the configured `ca_certificate`, writes the certificate, key, and CA to the PKI directory, and then serves mTLS. The panel's enroll handler verifies the node token pair instead of a one-time token and signs the CSR for `node.name()`. Re-enrollment is allowed while the token is valid.

**The agent fetches desired configuration on startup.** After starting its control listener, the agent polls `GET /api/v1/node-agent/nodes/{id}/configuration` with `Authorization: Bearer <token_id>.<token>`, converts the response to the action contract's `NodeConfig`, and applies it with the same code path as the `node.configure` action. A background retry handles the panel not being ready yet. Panel updates still push `node.configure` when the node is reachable; node registration no longer pushes because the node has not enrolled.

**The panel verifies node tokens on every node-facing route.** `NodeService::verify_token` accepts either `<token_id>.<secret>` or a bare secret, checks that a supplied token id equals the node id, and compares the secret in constant time against the decrypted stored token. Node-agent routes, remote routes, activity ingestion, and backup reports use it. Wings and the shim use the same `token_id`/`token` pair from the agent config.

**E2E uses its own database and a watcher-managed mock agent.** `just e2e` creates and migrates `leaf_e2e` and passes it to the API/worker; the dev `leaf` database is never dropped or seeded. The e2e script starts a background watcher that starts/restarts the mock agent when the shared `data/e2e-agent-config.yml` appears or changes; the API suite and browser flow create a node in the panel, fetch its generated `config.yml`, and write it to that file. This exercises the real config.yml onboarding flow without seeding the panel.

**Dev stacks start unconfigured.** `just dev-up` starts Postgres and the panel; `just dev-real` starts Postgres and the panel; `just dev` adds Vite. The admin registers a node in the panel, saves its `config.yml` to `data/agent-config.yml` (mock) or `data/node-config.yml` (real), then runs `just agent-up` or `just node-up`. The panel public URL defaults to `http://127.0.0.1:8080` for the dev panel so host-network node agents reach it; the mock agent runs with host networking and the panel maps `agent` to the host gateway.

## Risks / Trade-offs

- [No backend toolchain available in this environment] → Backend edits are made statically and all backend checks (`cargo fmt`, clippy, tests, e2e) are reported blocked rather than claimed green; frontend lint/tests and OpenSpec validation still run.
- [Node token id equals node id] → Less random than Pelican's token id, but the secret is 256-bit random and scoped to one node; the existing route shape already supports it. Rotating the secret invalidates the old one.
- [Old DB columns remain] → Avoids an unverified migration; columns are nullable and ignored by the new entity mapping. A follow-up cleanup migration can drop them.
- [Node fetches config after starting] → A brief window where the node is online before its desired config applies; the heartbeat and UI converge once the fetch succeeds, and retries continue.
- [E2E watcher] → The watcher starts/restarts the mock agent based on a shared file; a stale file from a previous run is removed at the start of `just e2e`.
- [Panel CA pinned in config.yml] → If the panel CA is replaced, every node's config must be regenerated; this is the intended security property (the node only trusts the panel it was configured for).
