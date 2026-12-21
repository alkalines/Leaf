# Tasks

## 1. Shared private-network model and firewall port

- [x] 1.1 Add red `agent-core` tests for `PrivateNetwork` derivation from instance kind and provider id: VM `10.100.0.0/16`, container `10.101.0.0/16`, game `10.102.0.0/16`, gateway `.1`, instance `.2`, `/24` subnet, validation of ids, and collision detection; implement `PrivateNetwork` and `InstanceFirewall` types and verify `cargo test -p agent-core` passes.
- [x] 1.2 Add red `agent-core` tests for `InstanceFirewallProvider` (apply rules, remove to bypass, read state, dynamic mappings, validation and unavailable errors) and the deterministic mock; implement the trait and mock and verify `cargo test -p agent-core` passes.

## 2. nftables firewall engine

- [x] 2.1 Create `backend/crates/node/nft-firewall` with red tests for rule validation (IPv4/CIDR, public address not private, private address inside subnet, unique subnets/public addresses, protocols, port ranges, ICMP without ports) and state registration/removal; implement the state model and validation and verify `cargo test -p nft-firewall` passes.
- [x] 2.2 Add red tests for nftables script rendering: `table inet leaf`, prerouting DNAT for allowed ports and bypass, postrouting SNAT to the public address, forward default-deny for enabled instances with deny-before-allow ordering and established/related acceptance, forward bypass acceptance, input drop for unmapped public addresses, and unrelated traffic left untouched; implement the renderer and verify `cargo test -p nft-firewall` passes.
- [x] 2.3 Add red tests for dynamic mappings: add, replace, delete, TTL clamping, expiry pruning, scope to the instance public address, and rendering as allow rules only while enabled; implement mapping operations and verify `cargo test -p nft-firewall` passes.
- [x] 2.4 Add red tests for the nft command adapter and manager: `nft -f -` apply, snapshot/verify/rollback on failure, serialized concurrent mutations, missing `nft` unavailable mapping, and state persistence; implement the adapter and manager with a fake command runner and verify `cargo test -p nft-firewall` passes.
- [x] 2.5 Add red renderer tests for instance-to-instance isolation (including bypassed instances) and instance-to-host service isolation; emit a global instance-subnet drop before established/related acceptance and drop new instance-to-host traffic except gateway DHCP/DNS, then verify `cargo test -p nft-firewall` passes.

## 3. Agent protocol and agent wiring

- [x] 3.1 Extend `agent.proto` with the instance kind and public address on `ApplyFirewallRequest`, a `GetInstanceFirewall` RPC and its state/mapping messages, and dynamic mapping add/delete RPCs; add red `agent-grpc` tests for mapping, validation, unavailable mapping, and mTLS rejection; implement the handlers and mock state and verify `cargo test -p agent-grpc` passes.
- [x] 3.2 Wire the nft firewall manager into `bins/agent` for the real provider, keeping the mock provider deterministic; add red agent tests for missing `nft` degradation and verify `cargo test -p leaf-agent` passes.

## 4. Per-instance provider networks

- [x] 4.1 Add red `provider-incus` tests that creating an instance creates a per-instance network with the derived subnet, gateway `.1`, DHCP range `.2`, and NAT disabled, attaches `eth0` to it, and deletes the network when the instance is deleted; implement the network calls and verify `cargo test -p provider-incus` passes.
- [x] 4.2 Add red `provider-wings` tests that creating a game server enables `force_outgoing_ip` and ensures the dedicated Docker bridge exists with the derived fixed subnet and gateway before Wings creates the container; implement the network provisioner over the Docker CLI and verify `cargo test -p provider-wings` passes.

## 5. Panel firewall wiring

- [x] 5.1 Add red `domain-nodes`/`agent-client` tests for carrying the instance kind and public address on `apply_firewall`; implement the gateway trait, adapter, and fakes and verify `cargo test -p domain-nodes -p agent-client` passes.
- [x] 5.2 Add red `app-firewall` tests that replacing rules sends the server kind and primary IPv4 address and that disabling clears the stored rules and enters bypass; implement the address lookup and mapping and verify `cargo test -p app-firewall` passes.
- [x] 5.3 Update `bins/api` and `http-core` testing wiring for the address allocator and verify the affected API router tests pass.

## 6. UPnP IGD responder

- [x] 6.1 Create `backend/crates/node/upnp-igd` with red tests for SSDP discovery replies and SOAP parsing/rendering of `GetExternalIPAddress`, `AddPortMapping`, and `DeletePortMapping`; implement the protocol handlers and verify `cargo test -p upnp-igd` passes.
- [x] 6.2 Add red tests for source-address instance resolution, public-address scoping, TTL clamping, TCP/UDP validation, disabled-firewall refusal, and expiry; implement the gateway over the firewall manager and verify `cargo test -p upnp-igd` passes.
- [x] 6.3 Wire the UPnP listener into `bins/agent` with configuration for bind address and maximum TTL; add red tests for disabled configuration and verify `cargo test -p leaf-agent` passes.

## 7. Dev stack and host Incus

- [x] 7.1 Add `panel-entrypoint.sh` and `node-entrypoint.sh`, update `docker/images.Dockerfile` to remove Incus/QEMU/systemd/nested Docker from the node image, add the static Docker CLI, copy BusyBox into the panel image, and update `docker-compose.yml` to three-container stacks with host sockets and Docker logs.
- [x] 7.2 Add the host Incus setup script and update `justfile` recipes (`node-up`, `node-webui`, `dev-real`, `dev-up`, `dev-logs`, `dev-down`, `agent-real`, `node-wings`) so the node container runs the agent and Wings without `exec`, and host socket failures print the setup command.
- [x] 7.3 Update `docs/agents/environment.md`, `docs/agents/node.md`, and `README.md` for the three-container stack, host Incus, host Docker, Docker logs, per-instance subnets, and the node firewall; validate compose with `docker compose config` where Docker is reachable.

## 8. Admin VM deletion and Incus deletion reconciliation

- [x] 8.1 Add red `provider-incus` tests in `backend/crates/node/provider-incus` for idempotent `InstanceProvider::delete`: a 404 on `get` is treated as already deleted, a running instance is force-stopped first, a 404 on `delete` is tolerated, and the per-instance network is always deleted when present while genuine transport or refusal errors still fail; implement the reconciliation and verify `cargo test -p provider-incus` passes (report blocked when Docker is unreachable).
- [x] 8.2 Extend `backend/crates/proto/proto/agent/v1/agent.proto` with `DeleteInstanceRequest.kind`; add red `agent-grpc` tests for kind-based provider resolution, invalid kind `INVALID_ARGUMENT`, idempotent `NotFound` success, and firewall removal on success or `NotFound`; implement the handler and verify `cargo test -p leaf-proto -p agent-grpc` passes (report blocked when Docker is unreachable).
- [x] 8.3 Add red `domain-nodes`, `agent-client`, and `app-servers` tests for passing the server kind on delete and updating the `FakeNodeGateway`; implement the gateway trait, adapter, fake, and callers in `app-servers/src/provisioning.rs`, `app-servers/src/service.rs`, `app-servers/src/transfer.rs`, and `http-remote/src/servers.rs`, then verify `cargo test -p domain-nodes -p agent-client -p app-servers -p http-remote` passes (report blocked when Docker is unreachable).
- [x] 8.4 Add red frontend tests for the admin VMs screen in `frontend/src/components/admin/servers.tsx`: Remove and Force delete row actions gated by `server delete`, confirmation dialogs, force delete `node_error` warning toast, error alert, and two-second polling while any row is deleting; implement and run the focused frontend tests (report blocked when Docker is unreachable).
- [x] 8.5 Document the existing `force` and `keep_backups` query parameters on `DELETE /api/v1/servers/{id}` in the `backend/crates/http/http-servers` utoipa path annotation and verify the affected `http-servers` tests pass (report blocked when Docker is unreachable).

## 9. Incus OS image catalog

- [x] 9.1 Add red `agent-core` tests for `OsImage`, `MediaProvider::supports_os_images`, and the deterministic mock catalog, and add the `ListOsImages` RPC and messages to `agent.proto` with updated `backend/crates/proto/src/lib.rs` method-list tests; implement the trait, mock, and proto and verify `cargo test -p agent-core -p leaf-proto` passes (report blocked when Docker is unreachable).
- [x] 9.2 Add red `provider-incus` tests for the curated catalog fetch through `UrlFetcher`: node architecture read from `GET /1.0` with host fallback and architecture mapping, architecture filtering, shortest canonical alias, latest-version VM and container flags, sorting and deduplication, and unavailable mapping on fetch or parse failure; implement `list_os_images` and verify `cargo test -p provider-incus` passes (report blocked when Docker is unreachable).
- [x] 9.3 Add red `agent-grpc` tests for `ListOsImages` aggregation across supporting media providers, `UNIMPLEMENTED` when none supports images, and `UNAVAILABLE` on fetch failure; implement the handler and verify `cargo test -p agent-grpc` passes (report blocked when Docker is unreachable).
- [x] 9.4 Add red `domain-nodes`, `app-media`, and `http-media` tests for `NodeGatewayParity::list_os_images`, `FakeNodeGateway::set_os_images`, `MediaService::list_os_images`, and `GET /api/v1/nodes/{id}/os-images` permission, visibility, malformed id, search, filter, and pagination behavior; implement the gateway, service, route, OpenAPI path, and schema in `backend/crates/http/http-media` and verify `cargo test -p domain-nodes -p app-media -p http-media` passes (report blocked when Docker is unreachable).
- [x] 9.5 Add red frontend tests for `frontend/src/components/admin/media/incus-images.tsx` rendered in `frontend/src/components/admin/media/operating-systems.tsx`: placement node selector with first-online default, columns, text filters, per-node page query, and error surfacing; implement and run the focused frontend tests (report blocked when Docker is unreachable).

## 10. Local templates and Incus image source

- [x] 10.1 Add red `domain-media`, `app-media`, `http-media`, and persistence tests for Local template metadata (`variant` and `alias`), removal of the distributions resource and media group artwork field, Incus-sourced template creation, and `source_kind` (`url`, `file`, or `incus`) validation; implement the domain, service, routes, and persistence changes and verify the affected crate tests pass (report blocked when Docker is unreachable).
- [x] 10.2 Add red `agent-core`, `agent-grpc`, `domain-nodes`, `agent-client`, and `provider-incus` tests for `DownloadMediaRequest.source_kind`, gateway propagation, and pulling an Incus image alias through an Incus image-source request; implement the protocol, gateway, and provider changes and verify the affected crate tests pass (report blocked when Docker is unreachable).
- [x] 10.3 Add red frontend tests for the Local templates table columns and Delete action, the Add local template sheet with Incus image and URL modes, placement node selector and catalog auto-fill, catalog error in the sheet, removal of the Distributions and Incus images sections, visibility-only media groups dialog, and the error-message fallback; implement `frontend/src/components/admin/media/operating-systems.tsx`, `templates.tsx`, and `frontend/src/lib/api.ts` and run the focused frontend tests (report blocked when Docker is unreachable).
- [x] 10.4 Regenerate the API client and OpenAPI document with `just gen-api` after the backend route and schema changes.
- [x] 10.5 Update `docs/agents/frontend.md`, `docs/agents/interface-design.md`, `docs/agents/rest-api.md`, `docs/agents/node.md`, `docs/agents/interface.md`, and the delta specs for Local templates, visibility-only media groups, template `variant` and `alias` fields, and the Incus image pull.

## 11. Local template download modes and wizard

- [x] 11.1 Add red `domain-media`, `app-media`, `http-media`, `http-servers`, and persistence tests for Local template `download_mode` (`dynamic` and `all_nodes`), source-dependent defaults, 422 rejection for dynamic URL or file templates and unknown modes, all-nodes downloads to every node, dynamic Incus availability on any node, and server creation passing `images:<alias>`; implement the domain, service, routes, and persistence changes and verify the affected crate tests pass (report blocked when Docker is unreachable).
- [x] 11.2 Add red `provider-incus` tests for creating an instance from `images:<alias>` through the simplestreams image source and reporting a failed pull; implement any provider changes and verify `cargo test -p provider-incus` passes (report blocked when Docker is unreachable).
- [x] 11.3 Add red frontend tests for the Add local template wizard in `frontend/src/components/admin/media/operating-systems.tsx` and `templates.tsx`: Incus Image choice opening a shadcn Dialog popup with placement node selector, search, and distro/image list, selection closing the popup and auto-filling metadata, minimal sheet controls, Advanced settings accordion manual metadata, URL mode, default download behavior, and catalog and placement error surfacing; implement and run the focused frontend tests (report blocked when Docker is unreachable).
- [x] 11.4 Regenerate the API client and OpenAPI document with `just gen-api` after the template `download_mode` request and view changes.
- [x] 11.5 Update `docs/agents/frontend.md`, `docs/agents/interface-design.md`, `docs/agents/rest-api.md`, `docs/agents/node.md`, and the delta specs for the wizard and `download_mode`.

## 12. Verification and archival

- [x] 12.1 Run `openspec validate rework-node-architecture --strict` and fix every validation issue.
- [x] 12.2 Run the affected crate tests, frontend tests, and `just verify` where the environment allows; report any command blocked by unreachable Docker or missing host sockets.
- [ ] 12.3 Sync the delta specs and archive the change once every task above is complete.
