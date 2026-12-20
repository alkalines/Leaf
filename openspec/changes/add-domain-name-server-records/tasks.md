# Tasks

## 1. Domain model and name server records

- [ ] 1.1 Write failing `domain-networking` tests for a `Domain` aggregate with normalized hostname validation, case-insensitive duplicate nameservers, non-empty nameserver sets, in-bailiwick glue requirement, out-of-bailiwick glue refusal, and in-bailiwick glue inherited from a panel nameserver host; implement the aggregate until the tests pass (red test first, then green).
- [ ] 1.2 Write failing `domain-networking` tests for `NameserverHost` validation (hostname, non-empty IPv4/IPv6 addresses, duplicate hostname refusal) and for the effective PTR computation from custom override, server hostname, and none; implement until green.
- [ ] 1.3 Write failing `domain-networking` tests for the IPv4 pool reverse DNS flag and custom PTR override lifecycle (refused on IPv6, cleared on release and on disable, effective name precedence); implement until green.
- [ ] 1.4 Add `dns.*` and `server:allocation.ptr_update` events to the closed `domain-audit` catalog with a category test and a contract test that every new event round-trips through its wire name; verify with `cargo test -p domain-audit`.
- [ ] 1.5 Verify `cargo test -p domain-networking -p domain-audit` passes and `domain` has no new outward dependencies.

## 2. Persistence and migration

- [ ] 2.1 Write failing persistence contract tests for domain, nameserver, and nameserver-host repositories and for pool address custom PTR overrides, including domain name uniqueness across owners and nameserver-host reference checks; implement the in-memory and Postgres repositories until green.
- [ ] 2.2 Add the database migration for domains, domain nameservers with glue, panel nameserver hosts, and pool address custom PTR overrides; write a seeded backfill test covering owned and ownerless zones, apex NS records, reverse-enabled pools, assigned and unassigned PTR names, and an existing DNS server, then implement the backfill and legacy drops after the backfill.
- [ ] 2.3 Verify persistence tests pass and the entity parity test lists the new tables and columns.

## 3. Application services and publishing

- [ ] 3.1 Write failing `app-dns` tests for domain create, read, nameserver replacement, and delete with default panel nameservers, ownership visibility, duplicate domain refusal, validation errors, 409 when no backend is configured, and push-before-commit so a backend failure leaves stored state unchanged; implement the domain nameserver service until green.
- [ ] 3.2 Write failing `app-dns` tests for panel nameserver host management, removal refusal when a domain references the host, and reverse zone apex NS records; implement until green.
- [ ] 3.3 Write failing `app-dns` tests for reverse DNS enable and disable: zone create and reuse, PTR publication for assigned addresses, refusal without nameserver hosts or backend, zone deletion only when unshared, custom override clearing, IPv6 refusal, and backend failure leaving state unchanged; implement until green.
- [ ] 3.4 Write failing `app-dns` tests for setting and clearing a custom PTR override with validation, reverse-enabled pool requirement, assigned address requirement, owner or administrator authorization, and backend failure leaving the override unchanged; implement until green.
- [ ] 3.5 Write failing tests that published domain zones contain only SOA, apex NS, and in-bailiwick glue records, and that a deleted domain's zone is removed before another user can recreate the name; implement until green.
- [ ] 3.6 Verify `cargo test -p app-dns` passes.

## 4. Automatic PTR synchronization and worker

- [ ] 4.1 Write failing tests for the desired reverse zone computation from assigned addresses, custom overrides, and server hostnames, and for idempotent reconciliation pushes; implement the reconciler until green.
- [ ] 4.2 Write failing tests for automatic PTR updates on IP assignment, release, server deletion, server hostname change, and server move, asserting that the server action succeeds while the DNS backend is unavailable and the reverse zone converges after the backend recovers; implement the hooks and durable reconciliation job until green.
- [ ] 4.3 Register the reconciliation job in the worker and verify retries with backoff, idempotency across duplicate job runs, and no lost work across a worker restart; verify with `cargo test -p app-servers -p jobs` and the worker tests.
- [ ] 4.4 Verify the integration tests for assignment, release, deletion, hostname change, and move pass.

## 5. HTTP API, permissions, and OpenAPI

- [ ] 5.1 Write failing `http-networking` router tests for domain endpoints (`GET/POST /api/v1/domains`, `GET/DELETE /api/v1/domains/{id}`, `PUT /api/v1/domains/{id}/nameservers`) and nameserver host endpoints (`GET/POST /api/v1/dns/nameserver-hosts`, `DELETE /api/v1/dns/nameserver-hosts/{id}`), covering `dns` permissions, owner/administrator visibility, 403, 404, 409, and 422; implement the handlers until green.
- [ ] 5.2 Write failing router tests for the pool reverse DNS toggle (`PUT /api/v1/ip-pools/{id}/reverse-dns`) and PTR override endpoints (`PUT/DELETE /api/v1/servers/{id}/allocations/{address}/ptr`), covering administrator-only toggling, owner/administrator access, stranger 404, subuser 403, reverse-disabled 409, unassigned 409, and unknown address 404; implement until green.
- [ ] 5.3 Remove the retired routes (`/api/v1/dns-servers`, `/api/v1/dns-plans`, `/api/v1/dns-zones`, `/api/v1/dns-zones/{id}/records`, `/api/v1/domain-forwardings`, `/api/v1/dns/reverse`, `/api/v1/dns/ptr`, `/api/v1/ip-pools/{id}/ptr`) and write failing tests asserting they return 404 and that no legacy DTOs remain; remove the dead handlers, DTOs, and service methods until green.
- [ ] 5.4 Regenerate the OpenAPI document and frontend client with `just gen-api`, update the DNS rows in `docs/agents/rest-api.md`, and verify the generated files match the generators.
- [ ] 5.5 Verify `cargo test -p http-networking -p http-servers` passes.

## 6. Audit and activity

- [ ] 6.1 Write failing audit tests for domain create, nameserver replacement, domain delete, nameserver host changes, reverse DNS enable and disable, and PTR set and clear, asserting actor, domain or pool, changed names, and no secrets; implement the audit calls until green.
- [ ] 6.2 Write failing tests that PTR override changes emit `server:allocation.ptr_update` and appear in the server Activity Log; implement until green.
- [ ] 6.3 Verify audit and activity tests pass and existing activity log scenarios remain green.

## 7. Frontend

- [ ] 7.1 Write failing component tests for the Domains page: sidebar entry gated by `dns list`, `ResourceTable` with name and nameservers, create sheet with nameserver rows prefilled from the panel default nameservers, nameserver replacement sheet, delete confirmation, API error display, and no page-level tabs; build the page and route until green.
- [ ] 7.2 Write failing component tests for the admin Network screen: Nameservers section managing panel nameserver hosts and a Reverse DNS switch on each IPv4 IP group with a confirmation dialog before disabling, no switch on IPv6 groups, and no DNS servers, plans, zones, records, domain forwarding, VPC, or security-group sections or requests; implement until green.
- [ ] 7.3 Write failing component tests for the server Network page Allocations card: effective PTR name and source display, owner and administrator edit and clear sheet, read-only or absent controls without permission, no edit action when the pool's reverse DNS is disabled, and API error display; implement until green.
- [ ] 7.4 Update navigation and E2E tests for the Domains entry, the admin Network nameservers and reverse DNS controls, the server Allocations PTR control, and the absence of the removed DNS surfaces.
- [ ] 7.5 Verify frontend tests and the interface style guard (`bun run lint`) pass.

## 8. Cleanup, reconciliation, and verification

- [ ] 8.1 Remove the legacy DNS server, plan, forwarding, zone, and generic record domain, persistence, service, and table code with no remaining callers, and drop the legacy tables after one release; verify no dead code or stale endpoints remain.
- [ ] 8.2 Update the active `minimal-interface` delta requirements so the admin Network screen offers the Nameservers section and the IPv4 reverse DNS switch instead of stating that reverse DNS is absent, the authenticated shell lists Domains, and the server Network page Allocations card includes the PTR control; verify no stale DNS references remain in docs or specs.
- [ ] 8.3 Add an end-to-end backend flow test covering domain creation with default nameservers through NS replacement, reverse DNS enablement, IP assignment PTR creation, custom override, release, and server move; verify with the focused backend test suites.
- [ ] 8.4 Run `just verify` and confirm every check passes.

## Workflow follow-up

- Run `openspec validate --all --strict`, archive the change, and verify the merged `dns` and `ip-management` specs.
