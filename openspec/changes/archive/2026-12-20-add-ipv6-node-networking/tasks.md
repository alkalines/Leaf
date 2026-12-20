# Tasks

## 1. IPv6 subnet modes and server-owned allocations

- [x] 1.1 Add red `domain-networking` tests for `Ipv6Mode` (`address` default, `router`, `mixed`), subnet size validation, server-owned address allocation, delegated `/64` prefix allocation with the router at the first host, address/prefix overlap refusal, mode-change refusal, release, and old payload defaults; implement them and verify `cargo test -p domain-networking` passes.
- [x] 1.2 Add red `domain-servers` tests for the `router` flag on `ServerAddress`; implement the field and update fakes and verify `cargo test -p domain-servers` passes.
- [x] 1.3 Add red `app-networking` tests for mode-aware server allocation, mixed-mode default address, listing owned IPv6 addresses and prefixes, IPv6 release on server deletion, and granting a router prefix to an existing server on a served node; implement them and verify `cargo test -p app-networking` passes.
- [x] 1.4 Add red `http-networking` tests for the subnet `mode` field on create, update, and view, `router_prefixes` in the view, the router-prefix grant route, and validation errors; implement them and verify `cargo test -p http-networking` passes.
- [x] 1.5 Add red `http-servers` tests for IPv6 addresses and router prefixes in the server address listing; implement the view field and verify `cargo test -p http-servers` passes.

## 2. Private IPv6 networks and firewall model

- [x] 2.1 Add red `agent-core` tests for the derived private IPv6 `/64` (`fd64`/`fd65`/`fd66`, gateway `::1`, instance `::2`, containment, overlap) and for IPv6 fields on the firewall target and state; implement them and verify `cargo test -p agent-core` passes.
- [x] 2.2 Add red `nft-firewall` tests for IPv6 public address validation, router prefix validation, private IPv6 validation, and state round-trip; implement them and verify `cargo test -p nft-firewall` passes.
- [x] 2.3 Add red `nft-firewall` renderer tests for IPv6 DNAT and SNAT of a public `/128`, bypass over IPv6, delegated prefix DNAT and non-NATed prefix egress, IPv6 instance isolation, IPv6 gateway DHCPv6/DNS/neighbor allowances, IPv6 input drops for public addresses and prefixes, IPv6 rule matching and `icmpv6`; implement the renderer and verify `cargo test -p nft-firewall` passes.

## 3. Protocol and panel wiring

- [x] 3.1 Extend `agent.proto` with the IPv6 public address, router prefix, and private IPv6 fields on the firewall messages; add red `agent-grpc` tests for mapping and validation; implement the handlers and verify `cargo test -p agent-grpc` passes.
- [x] 3.2 Add red `domain-nodes` and `agent-client` tests for carrying IPv6 public address and router prefix on `apply_firewall`; implement the gateway trait, adapter, and fakes and verify `cargo test -p domain-nodes -p agent-client` passes.
- [x] 3.3 Add red `app-firewall` tests that the push carries the server's individual public IPv6 address and delegated router prefix; implement the address resolution and verify `cargo test -p app-firewall` passes.

## 4. Provider IPv6 networks

- [x] 4.1 Add red `provider-incus` tests that creating an instance configures the bridge with the private IPv6 gateway `/64`, NAT disabled, stateful DHCPv6, and a pinned address range; implement it and verify `cargo test -p provider-incus` passes.
- [x] 4.2 Add red `provider-wings` tests that the Docker bridge is created with the private IPv6 subnet and gateway; implement the arguments and verify `cargo test -p provider-wings` passes.

## 5. Admin Network interface

- [x] 5.1 Add red frontend tests for the IPv6 subnet mode select, the allocated router prefix list, and granting a router prefix to a server; implement the sheet, regenerate the API client, and verify the frontend tests pass.

## 6. Verification and archival

- [x] 6.1 Update `docs/agents/node.md`, `openspec/specs/interface/spec.md`, and `docs/agents/interface-design.md` where behavior or interface copy changed; run `openspec validate --all --strict`.
- [x] 6.2 Run the affected backend and frontend tests and lints; report any command blocked by unreachable Docker or host sockets.
- [x] 6.3 Sync the delta specs and archive the change once every task above is complete.
