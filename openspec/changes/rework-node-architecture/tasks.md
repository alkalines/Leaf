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

## 8. Verification and archival

- [x] 8.1 Run `openspec validate rework-node-architecture --strict` and fix every validation issue.
- [ ] 8.2 Run the affected crate tests, frontend tests, and `just verify` where the environment allows; report any command blocked by unreachable Docker or missing host sockets.
- [ ] 8.3 Sync the delta specs and archive the change once every task above is complete.
