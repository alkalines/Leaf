# Design

## Context

See `proposal.md` for motivation. The current backend is a general DNS hosting surface: `domain_networking::dns` defines `DnsServer` (registered PowerDNS servers with encrypted database passwords), `DnsZone` (domain, optional owner, TTL, reverse flag, generic records of type A, AAAA, CNAME, MX, TXT, NS, SRV, SOA, and PTR), `DomainForwarding`, and the `DnsBackend` port (`probe`, `push_zone`, `delete_zone`) implemented by `LocalDnsBackend` and `PowerDnsHttpBackend` and selected by `LEAF_DNS_BACKEND`. `domain_platform` defines `DnsPlan` limits. `app_dns::DnsService` pushes zones synchronously before answering and exposes server registration, zone and record CRUD, plans, forwardings, `enable_reverse_dns` (creates a reverse zone for a pool network with a synthetic `ns1.<reverse-zone>` NS record), and `set_ptr` (stores a PTR string on the pool address and, when reverse DNS is enabled, syncs the covering reverse zone). HTTP routes live in `http-networking`: `/api/v1/dns-servers`, `/api/v1/dns-plans`, `/api/v1/dns-zones`, `/api/v1/dns-zones/{id}/records`, `/api/v1/domain-forwardings`, `/api/v1/dns/reverse`, `/api/v1/dns/ptr`, and `/api/v1/ip-pools/{id}/ptr`. The PTR routes do not check ownership or whether reverse DNS is enabled, and `/api/v1/dns/ptr` does not use the actor at all. Pools carry `reverse_dns: bool` and addresses carry `ptr: Option<String>` in `domain_networking::pool`, and `reverse_zone_name`/`reverse_record_name` already produce `in-addr.arpa` names. Servers carry an optional guest `hostname` validated by `Server::set_hostname`, and IP assignment, release, server deletion, hostname changes, and transfers do not touch DNS at all. Permissions `dns list`, `dns view`, `dns create`, `dns update`, and `dns delete` already exist in `domain-access`, and `domain-audit` has a closed `AuditEvent` catalog with `ip.*`, `server.*`, and `server:*` names.

The active `minimal-interface` change removed the admin DNS surfaces and states in its design that the replacement domain name server records and reverse DNS capability is planned here while the old endpoints stay until then. Its admin-console delta says the Network screen SHALL NOT offer DNS servers, DNS plans, zones, records, domain forwarding, VPCs, security groups, or reverse DNS; its interface and servers deltas define the current sidebar and server Network page.

## Goals / Non-Goals

**Goals:**

- Keep the panel out of the DNS hosting business: one deployment-configured backend, no PowerDNS server registry, no DNS plans, no generic records, no domain forwarding.
- Give domain owners a precise, validated way to manage the name server records that delegate their domains, including in-bailiwick glue.
- Make reverse DNS for IPv4 pool addresses correct: PTR records exist only for assigned addresses, follow assignment, release, hostname changes, moves, and deletion, and can be overridden by the owner or an administrator.
- Make automatic PTR synchronization durable and independent of the triggering server action, while manual changes stay synchronous and fail cleanly.
- Put the replacement surfaces where their owners act: a Domains page in the normal shell, nameservers and reverse DNS toggles on the admin Network screen, and PTR editing on the server Network page Allocations card.

**Non-Goals:**

- DNS hosting for arbitrary record types (A, AAAA, CNAME, MX, TXT, SRV), DNS plans, multiple PowerDNS servers, domain forwarding, or VPC and security-group cleanup beyond what `minimal-interface` already removed.
- IPv6 reverse DNS (`ip6.arpa`) and IPv6 PTR records; IPv6 pools do not offer reverse DNS in this change.
- Changing server allocation, hostname, or transfer semantics beyond emitting PTR synchronization.
- New permissions; the existing `dns` permissions, `ip-pool update`, and server owner/administrator access cover the new actions.

## Decisions

### One deployment-configured backend, no DNS hosting product

Keep the `DnsBackend` port and the `PowerDNS` HTTP adapter, but remove the admin-managed `dns_servers` registry, `DnsPlan`, `DomainForwarding`, and generic record CRUD from the domain, application, HTTP, and interface layers. The backend endpoint, port, and API key move to deployment configuration (environment variables for the PowerDNS HTTP endpoint and API key, replacing the `LEAF_DNS_BACKEND` switch's dependence on a stored row), with the existing first registered server migrated into that configuration. When no backend is configured, publishing a domain change or enabling reverse DNS fails with 409, matching today's "no dns server is registered" conflict. The alternative of keeping one hidden `dns_servers` row was rejected because it preserves the server registry model and its encrypted-credential CRUD without an owner. The alternative of dropping PowerDNS entirely was rejected because the panel must publish reverse zones for its own IPv4 ranges and domain delegation records for the configured backend.

### Domains carry name server records, not generic records

Replace `DnsZone`'s generic record vector with a domain aggregate: a normalized lowercase domain name, an optional owner (`Option<UserId>`, preserved from `DnsZone` so administrator-created ownerless domains stay representable), and a non-empty set of name server records. Each name server record is a hostname plus optional glue addresses. Hostnames are validated with the same label rules as server hostnames, compared case-insensitively, accept a trailing dot, and are stored without it. Glue is required when the nameserver hostname equals the domain or is a subdomain of it (in-bailiwick) and is refused when the hostname is outside the domain. In-bailiwick nameservers that match a configured panel nameserver host inherit that host's addresses when the request supplies none. Domains are globally unique across owners; a duplicate name is refused with 409 regardless of owner. A domain created without explicit nameservers uses all configured panel nameserver hosts and is refused with 422 when none exist. The alternative of keeping generic `DnsRecord` rows with an NS-only filter was rejected because it keeps the record editor model and its validation surface for types the panel no longer serves.

### Panel nameserver hosts are first-class and are the glue source

A `NameserverHost` (hostname plus one or more IPv4 or IPv6 addresses) is managed by administrators. It provides the default nameservers for new domains, the glue for in-bailiwick nameservers that reference it, and the apex NS records for reverse zones. Removing a host referenced by any domain's nameserver set is refused with 409, and a hostname that is also in use as a domain name is allowed because a host can be the nameserver for other domains. The alternative of reading nameservers from panel settings as plain strings was rejected because glue addresses need validation, uniqueness, and reference checks that settings values do not provide. The alternative of letting each domain invent in-bailiwick nameservers without glue was rejected because the published zone would be unresolvable.

### Synchronous publishing for manual changes

Domain create, nameserver replacement, domain delete, reverse DNS enable and disable, and PTR override set and clear push the affected zone to the backend before the panel commits or answers, preserving the existing `DnsService` invariant that a backend failure leaves stored state unchanged. The pushed zone contains only SOA, the apex NS records, in-bailiwick glue A and AAAA records for domains, and PTR records for reverse zones. Delete removes the zone from the backend before deleting the stored record. The alternative of writing first and reconciling later was rejected for manual changes because the caller expects the change to be live when the request succeeds.

### Durable reconciliation for automatic PTR changes

Automatic PTR changes come from IP assignment, release, server deletion, hostname changes, and server moves. The panel persists the desired state (the pool's reverse DNS flag, each assigned address's custom override, and the server hostname) and enqueues a reverse-zone reconciliation job instead of pushing inline. The worker claims pending reconciliations, recomputes the affected reverse zone from desired state, pushes it, and retries with backoff until the push succeeds; pushing the same desired state twice is idempotent. The triggering IP or server action never fails because the DNS backend is unavailable. The alternative of pushing inline and failing the server action was rejected because provisioning and moves must not depend on DNS availability. The alternative of an in-memory retry loop was rejected because it loses work on restart; the existing durable job pattern in the worker is reused.

### Effective PTR names and reverse zone lifecycle

The stored model keeps the custom override on the pool address and computes the effective PTR name as the custom name when set, otherwise the assigned server's hostname, otherwise none. Keeping the override separate from the server hostname means a hostname change updates every automatic PTR without rewriting addresses, and clearing an override restores the automatic name. Enabling reverse DNS for an IPv4 pool requires a configured backend and at least one panel nameserver host, creates the reverse zone for the pool's network or reuses the existing zone for the same network, and publishes PTR records for every assigned address with an effective name. Disabling removes the pool's PTR records, clears every custom override in the pool, and deletes the zone unless another reverse-enabled pool shares the same network. Releasing an address clears its custom override; deleting a server releases its addresses. IPv6 pools are refused with 422. The alternative of storing only a materialized PTR string was rejected because hostname changes and moves would leave stale records.

### Permissions and audit

Domain endpoints keep the existing permission extractors: `dns list` to list visible domains (own domains, or every domain for administrators), `dns view` to read one, `dns create` to create, `dns update` to replace nameservers, and `dns delete` to delete. A caller who is neither the owner nor an administrator receives 404 for a domain, matching server visibility, and a caller lacking the permission receives 403. Nameserver host management and reverse DNS toggles are administrator-only; the toggle requires `ip-pool update` because it changes a pool property. PTR override endpoints use server access: the server owner or an administrator may set or clear a custom PTR, a stranger receives 404, and a visible caller without that access receives 403. Identity comes from the verified session, never from the request body. New closed audit events (`dns.domain_created`, `dns.domain_deleted`, `dns.nameservers_updated`, `dns.nameserver_hosts_updated`, `dns.reverse_dns_enabled`, `dns.reverse_dns_disabled`, `dns.ptr_updated`, `dns.ptr_cleared`) carry actor, domain or pool, and changed names; PTR changes also emit `server:allocation.ptr_update` for the server Activity Log. No secrets are stored on these entities, so audit entries carry names only.

### API surface

The replacement routes are `GET/POST /api/v1/domains`, `GET/DELETE /api/v1/domains/{id}`, `PUT /api/v1/domains/{id}/nameservers` (replace the set atomically with `{ nameservers: [{ nameserver, glue? }] }`), `GET/POST /api/v1/dns/nameserver-hosts` and `DELETE /api/v1/dns/nameserver-hosts/{id}`, `PUT /api/v1/ip-pools/{id}/reverse-dns` with `{ enabled }`, and `PUT/DELETE /api/v1/servers/{id}/allocations/{address}/ptr` with `{ name }`. Domain views carry name, owner, nameservers with glue, and timestamps; pool views carry the reverse DNS flag; server allocation views carry the effective PTR name, its source (`custom`, `hostname`, or none), and whether reverse DNS is enabled for the pool. The retired routes `/api/v1/dns-servers`, `/api/v1/dns-plans`, `/api/v1/dns-zones`, `/api/v1/dns-zones/{id}/records`, `/api/v1/domain-forwardings`, `/api/v1/dns/reverse`, `/api/v1/dns/ptr`, and `/api/v1/ip-pools/{id}/ptr` are removed. The alternative of extending the zone and record routes with NS-only filters was rejected because it keeps the removed surface alive.

### Interface surfaces and reconciliation with `minimal-interface`

The normal authenticated shell adds a Domains sidebar entry shown when the caller holds `dns list`; the Domains page lists visible domains in the shared `ResourceTable` with name and nameservers columns, creates a domain from a sheet with name and nameserver rows prefilled from the panel default nameservers, replaces the nameserver set in a sheet, and deletes after confirmation. The admin Network screen adds a Nameservers section for panel nameserver hosts and a Reverse DNS switch on each IPv4 IP group row with a confirmation dialog before disabling. The server Network page Allocations card shows each assigned address's effective PTR name, a source label, and an edit action opening a sheet to set or clear the custom name for the owner or an administrator; callers without permission see the value read-only, and pools with reverse DNS disabled show no edit action. All screens use the shared primitives, no page-level tabs, permission-gated controls, and API errors kept in the form. Because `minimal-interface` is active and currently states that the Network screen SHALL NOT offer reverse DNS and lists only Servers and Settings in the sidebar, the implementation SHALL update those active delta requirements in the same session so the merged specs do not contradict each other.

### Migration

The migration creates tables for domains, domain nameservers (with glue addresses), and panel nameserver hosts, and adds a custom PTR override column to pool addresses. Existing user-created zones become domains owned by their owner with their apex NS records carried over; reverse zones of pools with `reverse_dns = true` are retained; existing PTR names on assigned addresses become custom overrides and PTR names on unassigned addresses are dropped; existing ownerless zones become administrator-managed domains. The first registered `dns_servers` row becomes the deployment backend configuration and remaining rows are dropped; `dns_plans` and `domain_forwardings` are dropped; generic non-NS records are discarded. The legacy tables are dropped after one release once no reads remain, with a rollback point before the drop.

## Risks / Trade-offs

- [Contradiction with the active `minimal-interface` admin-console, interface, and servers deltas] → update those delta requirements in the same session as implementation and add a navigation test asserting the Domains entry and the absence of the removed DNS sections.
- [Backend outage during manual changes] → keep push-before-commit so the caller sees the failure and stored state stays consistent; surface the backend error without partial writes.
- [Backend outage during automatic PTR sync] → persist desired state and reconcile with retries; test that assignment, release, hostname change, move, and deletion succeed while the backend is down and converge after it recovers.
- [Zone drift from partial pushes or retries] → recompute the full zone from desired state and push it idempotently; test duplicate reconciliation runs.
- [In-bailiwick glue mistakes] → validate glue presence and placement in the domain aggregate and reject invalid input with 422 before any backend call.
- [Data loss during migration] → backfill inside one transaction with seeded rows for owned zones, reverse zones, assigned and unassigned PTR names, and an existing DNS server; test the backfill before dropping legacy tables.
- [Shared reverse zones between pools on the same network] → delete the zone only when no other reverse-enabled pool shares it and recompute PTRs from all pools in the zone.

## Migration Plan

1. Add the domain, nameserver, nameserver-host, and PTR override schema and domain/application ports; keep the legacy endpoints until the new routes and client exist.
2. Backfill domains, nameservers, nameserver hosts, reverse zones, and PTR overrides; move the registered DNS server into deployment configuration.
3. Switch the service and HTTP routes to the new API, wire PTR synchronization into IP assignment, release, hostname change, moves, and deletion, and add the worker reconciliation job.
4. Regenerate the OpenAPI client and build the Domains page, admin Network controls, and server Allocations PTR control; update the active `minimal-interface` deltas.
5. Remove the legacy routes, dead code, and legacy tables after one release. Rollback before the drop step restores the legacy routes while keeping migrated domains and reverse zones readable.
