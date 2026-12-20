# Design

## Context:

See `proposal.md` for motivation. `Ipv6Subnet` in `domain-networking` stores a CIDR, gateway, DNS servers, node scope, and a `BTreeSet` of allocated addresses without server ownership; `ServerAddressAllocator::list` returns only IPv4 pool addresses. `PrivateNetwork` in `agent-core` derives one IPv4 `/24` per instance, and `nft-firewall` renders one `table inet leaf` with IPv4 DNAT/SNAT, forwarding, and input rules. `provider-incus` creates per-instance bridges with IPv6 off and `provider-wings` creates per-instance Docker bridges without IPv6. The node firewall state and the agent protocol carry a single IPv4 `public_ip`.

## Goals / Non-Goals:

**Goals:**

- Let an IPv6 subnet serve individual public addresses, delegated router prefixes, or both, with individual addresses as the default.
- Bind IPv6 allocations to servers so they are listed, released, and applied by the firewall.
- Give every instance a private IPv6 `/64`, and map or route its public IPv6 through the node firewall with the same security model as IPv4.
- Keep IPv4 behavior and persisted firewall state compatible.

**Non-Goals:**

- An in-panel request and approval workflow for router prefixes; an administrator grants the prefix on request.
- Dynamic mappings (UPnP IGD) over IPv6.
- DHCPv6 prefix delegation to instances; router prefixes are static delegations.
- Per-client firewall rules inside a delegated prefix.
- IPv6 VPCs or IPv6 address PTR management.

## Decisions:

### IPv6 subnet modes and allocations:

`Ipv6Mode` has three values: `address` (default), `router`, and `mixed`. An `address` subnet allocates one public `/128` per server; a `router` subnet allocates one `/64` delegated prefix per server; a `mixed` subnet allocates individual addresses by default and also allows an administrator to grant a router prefix to a server. A delegated prefix has a fixed `/64` length and its router address is the first host of the prefix (`prefix::1`). Because the first `/64` block of a subnet contains the gateway, `router` and `mixed` modes require a subnet prefix shorter than `/64` (for example `/48` or `/56`); creating, updating, or changing the mode of a smaller subnet is refused with a validation error.

`Ipv6Subnet` keeps `allocated: BTreeSet<Ipv6Addr>` for backward-compatible payloads and admin manual allocations, and adds two serde-defaulted maps: address owners (`BTreeMap<Ipv6Addr, ServerId>`) and router prefixes (`BTreeMap<ServerId, Ipv6Cidr>`). Individual allocation skips addresses inside any delegated prefix; prefix allocation finds the first aligned `/64` block that does not contain the gateway, an allocated address, or another prefix. Mode changes are refused while existing allocations are incompatible (switching to `address` with prefixes present, or to `router` with owned addresses present). Releasing a server removes both its address and its prefix. Existing subnet payloads without the new fields decode with mode `address` and empty maps, so no migration is needed.

### Server addresses and the panel flow:

`ServerAddress` gains `router: bool`; a router allocation carries the prefix CIDR in `address`, while an individual allocation carries the `/128`. `NetworkingService` implements the allocator: `allocate` picks the first IPv6 subnet on the node (`subnets_on`) and allocates an individual address in `address`/`mixed` mode or a router prefix in `router` mode; `list` returns owned IPv6 addresses and prefixes alongside pool addresses; `release_server` also releases IPv6 allocations. A new `POST /api/v1/ipv6-subnets/{id}/router-prefixes` endpoint with a `server_id` body lets an administrator grant a router prefix from a `router` or `mixed` subnet to an existing server; the server must belong to a node the subnet serves. The IPv6 subnet view adds `mode` and `router_prefixes`. The IPv6 subnet sheet offers a mode select and, when the subnet is in `router` or `mixed` mode, lists allocated prefixes and lets the administrator grant a prefix to a chosen server.

### Private IPv6 derivation:

`PrivateNetwork` keeps its serialized `kind` and IPv4 `subnet` fields and derives the private IPv6 `/64` from them, so firewall state persists without a schema change and providers and the firewall agree without shared state. The first 16-bit group is `fd64` for VMs, `fd65` for Incus containers, and `fd66` for game containers; the second group is the same FNV-1a hash octet as the IPv4 subnet's third octet; the remaining groups are zero. The gateway is `::1` and the instance address is `::2`. Two instances collide on IPv6 exactly when they collide on IPv4, so the existing collision check covers both families.

### nftables IPv6 model:

The same `table inet leaf` renders IPv6 beside IPv4 in every chain:

- `prerouting` (nat): for an individual public `/128`, DNAT allowed ports to the private IPv6 address, or all traffic in bypass mode, using `ip6 daddr <public> ... dnat ip6 to [<private>]:<port>`; for a delegated router prefix, DNAT every destination in the prefix to the private IPv6 address (`ip6 daddr <prefix> dnat ip6 to <private>`), so the instance receives its prefix regardless of the instance's own port rules.
- `postrouting` (nat): source-NAT the instance's private IPv6 subnet to its individual public `/128` when it has one, otherwise to the router address of its delegated prefix; allow egress sourced from a delegated prefix without NAT (`ip6 saddr <prefix> oifname "<uplink>" accept`) so clients keep their public addresses.
- `forward` (filter): drop traffic whose source and destination are both instance private IPv6 subnets before any accept; keep the family-independent established/related accept; accept instance outbound traffic; apply allow and deny rules to IPv6; accept traffic DNATed from a delegated prefix to the instance (`ct status dnat ip6 daddr <private> accept`); drop remaining inbound traffic to an enabled instance private IPv6 subnet; accept all forwarding for bypassed instances; accept forwarding from delegated prefixes.
- `input` (filter): allow DHCPv6, DNS, and neighbor discovery from each instance private IPv6 subnet to its own gateway, then drop other new traffic from instance private IPv6 subnets and new traffic addressed to public IPv6 addresses or delegated prefixes owned by the node, so node services are not reachable over IPv6.

`ValidatedRule` parses source and destination as an IPv4 address/CIDR, an IPv6 address/CIDR, or `any`; a rule with an IPv4 match renders only in IPv4 rules, one with an IPv6 match renders only in IPv6 rules, and `any` renders in both. The `icmp` protocol renders as `meta l4proto icmp` for IPv4 and `meta l4proto icmpv6` for IPv6. Dynamic mappings stay IPv4-only.

### Protocol and wiring:

`ApplyFirewallRequest` adds `public_ipv6` (an individual `/128`) and `public_ipv6_prefix` (a delegated CIDR) as additive fields; `InstanceFirewallState` adds `public_ipv6`, `public_ipv6_prefix`, `private_cidr_v6`, and `private_ip_v6`. `FirewallTargetSpec` in `domain-nodes` gains matching `public_ipv6` and `public_ipv6_prefix` options. `FirewallService::push` resolves the server's owned addresses: the first non-router IPv6 address becomes `public_ipv6` and the first router IPv6 prefix becomes `public_ipv6_prefix`. `agent-core::InstanceFirewallTarget` and `InstanceFirewallState` carry typed IPv6 values (`Ipv6Addr` and a validated `Ipv6Prefix`), validated in `nft-firewall` so public addresses cannot fall inside the instance's private IPv6 subnet or another instance's private subnet. The agent still pushes firewall state only when rules or a plan change, matching IPv4.

### Provider networks:

`provider-incus` creates each per-instance bridge with `ipv6.address=<v6 gateway>/64`, `ipv6.nat=false`, `ipv6.dhcp.stateful=true`, and `ipv6.dhcp.ranges=<v6 instance>-<v6 instance>`, so the instance receives the deterministic private IPv6 address over DHCPv6. `provider-wings` passes `--ipv6 --subnet <v6 cidr> --gateway <v6 gateway>` to `docker network create` for the per-container bridge. Public addresses are never attached to instance interfaces.

## Risks / Trade-offs:

- [Subnet size requirement] Router and mixed mode refuse subnets of `/64` or smaller because the gateway occupies the only `/64` block; administrators need a `/63` or larger allocation to delegate prefixes.
- [Deterministic IPv6 collisions] The private IPv6 `/64` shares the IPv4 hash input, so a hash collision conflicts both families; the firewall manager already refuses the second registration.
- [Routed prefix egress is not source-NATed] Clients behind an instance's router keep their public prefix addresses on egress by design; the node forwards the prefix and drops instance-to-instance traffic, but per-client filtering inside the prefix is the instance's responsibility.
- [Docker IPv6 depends on daemon support] Creating an IPv6 Docker bridge fails with Docker's error when the daemon cannot allocate IPv6 subnets; server creation surfaces that error instead of falling back to a shared network.
- [Firewall application timing] A newly granted router prefix reaches the node on the next firewall push (rule save, plan apply, or disable), the same timing as IPv4 NAT today.

## Testing:

Domain tests cover mode validation, subnet size validation, server-owned address and prefix allocation, collision between addresses and prefixes, mode-change refusal, release, and old payload decoding. App-networking tests cover allocation per mode, mixed-mode default, listing, release, and the router-prefix grant. HTTP tests cover the mode fields, router prefix view, and grant endpoint. `agent-core` tests cover private IPv6 derivation and IPv6 firewall targets. `nft-firewall` tests render IPv6 DNAT, SNAT, routed prefix forwarding, isolation, input drops, IPv6 rule matching, and validation failures. `agent-grpc` and `agent-client` tests cover the new proto fields. Provider tests cover the Incus IPv6 bridge configuration and Docker IPv6 arguments. Frontend tests cover the subnet mode select and router prefix list and grant.
