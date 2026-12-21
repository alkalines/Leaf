# Proposal

## Why:

Administrators configure IPv6 subnets on the Network screen, and servers can request an IPv6 address, but the IPv6 subnet never reaches an instance. The panel allocates an unowned address and forgets it: server address listings and release ignore IPv6, the per-instance provider networks are IPv4-only, and the node firewall renders only IPv4 DNAT/SNAT. IPv6 is therefore panel bookkeeping instead of working connectivity.

The IPv6 subnet form also has one shape only. In IPv6 deployments a server usually needs either one public client address or a routed prefix that the server's own router distributes to its clients; administrators need to choose which one a subnet offers.

## What Changes:

- **IPv6 subnet modes:** an IPv6 subnet carries a mode: individual client addresses (default), routed router subnets, or both. A router subnet delegates a `/64` prefix per server with the router address at the first host of the prefix. The subnet must be larger than `/64` for router or mixed mode.
- **Server-bound IPv6 allocations:** creating a server with IPv6 allocates a server-owned public IPv6 address in address or mixed mode and a delegated `/64` prefix in router mode; mixed mode defaults to an individual address. An administrator can grant a router prefix to an existing server from a router or mixed subnet. Server address listings include IPv6 allocations and deleting a server releases them.
- **Per-instance private IPv6:** every instance also owns a deterministic private IPv6 `/64` derived alongside its IPv4 private `/24`. Incus bridges and Wings Docker bridges are created with that private IPv6 subnet and NAT disabled.
- **IPv6 node firewall:** the node firewall maps an instance's public IPv6 address to its private IPv6 address with DNAT and source-NATs egress to the public address, using the same allow, deny, and bypass behavior as IPv4. A delegated router prefix is forwarded to the instance and its egress is allowed without source NAT so clients keep their public addresses. Instances stay isolated from each other and from host services over IPv6.
- **IPv6 firewall rules:** rule source and destination accept IPv6 addresses and CIDRs; an IPv4 rule applies to IPv4 traffic, an IPv6 rule to IPv6 traffic, and `any` to both.
- **Agent protocol:** firewall application carries the server's public IPv6 address and delegated router prefix, and the firewall state reports the IPv6 public and private addresses.
- **Admin Network screen:** the IPv6 subnet sheet offers the mode, shows allocated router prefixes, and grants a router prefix to a server.

## Capabilities

### Modified Capabilities:

- `ip-management`: IPv6 subnet modes, server-owned IPv6 address and router-prefix allocations, allocation release, and server address listings.
- `firewall`: IPv6 public address NAT, routed prefix forwarding, IPv6 tenant isolation and host protection, and IPv6 rule matching.
- `node-runtime`: per-instance private IPv6 subnets on Incus and Docker bridges and IPv6 node firewall rendering.
- `agent-protocol`: IPv6 public address, router prefix, and private IPv6 fields on the firewall messages.
- `admin-console`: IPv6 subnet mode and router prefix management on the Network screen.

## Impact:

`backend/crates/domain/domain-networking`, `backend/crates/domain/domain-servers`, `backend/crates/domain/domain-nodes`, `backend/crates/app/app-networking`, `backend/crates/app/app-firewall`, `backend/crates/http/http-networking`, `backend/crates/http/http-servers`, `backend/crates/infra/agent-client`, `backend/crates/proto`, `backend/crates/node/agent-core`, `backend/crates/node/nft-firewall`, `backend/crates/node/agent-grpc`, `backend/crates/node/provider-incus`, `backend/crates/node/provider-wings`, the frontend Network screen and server address views, and the affected OpenSpec specs. No database migration is needed because IPv6 subnets persist as JSON with serde defaults. Out of scope: an in-panel user request/ticket workflow for router prefixes (the administrator performs the grant on request), UPnP or dynamic mappings over IPv6, DHCPv6 prefix delegation, per-client filtering inside a delegated prefix, and IPv6 VPCs.
