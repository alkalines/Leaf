# Tasks

## 1. Domain model and persistence

- [x] 1.1 Extend `Server` with hostname, template/ISO reference, notes, tags, lock, rescue, bandwidth, speed caps, plan reference, and the new states (`rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`), with transitions and tests
- [x] 1.2 Add `domain-media` (templates, ISOs, media groups, distributions) with ports and fakes
- [x] 1.3 Add `domain-storage` (pools, storage servers, volumes, orphaned disks, health) with ports and fakes
- [x] 1.4 Add `domain-networking` (IP pools, IPv6 subnets, VPCs, subnets, security groups, NAT gateways, peering, bandwidth) with ports and fakes
- [x] 1.5 Add `domain-firewall` (plans, rules, server firewall) with ports and fakes
- [x] 1.6 Add `domain-backups` (destinations, plans, backups, rotation, history) with ports and fakes
- [x] 1.7 Add `domain-operations` (tasks, bulk operations, audit logs, monitoring samples, alerts) with ports and fakes
- [x] 1.8 Add `domain-platform` (node groups, server groups, HA, imports, baremetal hierarchy, load balancers, passthrough, VirtAI settings, plans, per-action ACLs, API credentials, notices, email, branding, recipes, hooks, panel settings) with ports and fakes
- [x] 1.9 Add migrations and SeaORM entities for all new tables and columns, keeping existing rows valid
- [x] 1.10 Add persistence adapters and repository contract tests for every new port

## 2. Provider protocol and agent

- [x] 2.1 Extend `agent.proto` with media, storage, lifecycle, network, console VNC, and passthrough operations, including forced stop
- [x] 2.2 Add `MediaProvider`, `StorageProvider`, `LifecycleProvider`, `NetworkProvider`, `ConsoleProvider`, and `PassthroughProvider` traits with contract suites and unsupported defaults in `agent-core`
- [x] 2.3 Register the new traits in `ProviderRegistry` and expose capability presence
- [x] 2.4 Implement the traits in `MockProvider` and pass every contract suite
- [x] 2.5 Implement the traits in `provider-incus` against Incus and verify the contract suites over a fake transport plus a live check on the node
- [x] 2.6 Implement the game-server subset in `provider-wings` and the matching `wings-shim` endpoints
- [x] 2.7 Map the new protocol messages in `agent-grpc` with tests per operation

## 3. Application services

- [x] 3.1 Extend `app-servers` with rebuild, clone, rescue, lock, self-shutdown, hostname, root password, notes, tags, and advanced configuration
- [x] 3.2 Add resize and plan upgrade in `app-servers`
- [x] 3.3 Add migration (live, offline, disk, QCOW2) in `app-servers`
- [x] 3.4 Add `app-media` for templates, template creation, ISO library, and media groups
- [x] 3.5 Add `app-storage` for pools, storage servers, volumes, orphaned disks, and health
- [x] 3.6 Add `app-networking` for IP pools, IPv6, VPC, security groups, NAT gateways, peering, and bandwidth with overuse suspension
- [x] 3.7 Add `app-firewall` for plans, application, server firewall, and CSF/native adapters
- [x] 3.8 Add `app-dns` for PowerDNS servers, zones, records, reverse zones, DNS plans, and domain forwarding
- [x] 3.9 Add `app-backups` for destinations, plans, manual and scheduled backups, rotation, restore, history, and database backups
- [x] 3.10 Add `app-operations` for tasks, cancellation, bulk operations, audit logs, and monitoring with CPU-threshold auto-suspension
- [x] 3.11 Add `app-clustering` for master/slave sync, node groups, server groups, HA failover, and DHCP rebuild
- [x] 3.12 Add `app-platform` for recipes and hooks, imports, baremetal, load balancers, passthrough, VirtAI assistant settings, VPS tools, plans, per-action ACLs, API credentials, notices, email, branding, and panel operations

## 4. HTTP API

- [x] 4.1 Add server lifecycle endpoints (rebuild, clone, rescue, lock, hostname, root password, notes, tags, configuration)
- [x] 4.2 Add resize, plan upgrade, and migration endpoints
- [x] 4.3 Add media endpoints (templates, ISOs, media groups, distributions) with admin and end-user scopes
- [x] 4.4 Add storage endpoints (pools, storage servers, volumes, orphaned disks, disks, health)
- [x] 4.5 Add networking endpoints (IP pools, IPv6 subnets, VPCs, subnets, security groups, NAT gateways, peering, bandwidth, DNS, domain forwarding)
- [x] 4.6 Add firewall endpoints (plans, apply, server firewall, CSF, native)
- [x] 4.7 Add backup endpoints (destinations, plans, create, restore, history, database backup and restore)
- [x] 4.8 Add operations endpoints (tasks, bulk operations, logs, monitoring, alerts, graphs)
- [x] 4.9 Add clustering, platform, and panel endpoints (nodes groups, HA, imports, baremetal, load balancers, passthrough, VirtAI settings, VPS tools, plans, ACLs, API credentials, notices, email, branding, panel operations, second factors, LDAP, social login, sessions, password reset)
- [x] 4.10 Enforce ACLs on every admin endpoint, maintenance-mode guard, API credential bearer authentication with API logging, and document every route in OpenAPI
- [x] 4.11 Update `bins/api` and `bins/worker` wiring and regenerate the frontend client

## 5. Frontend

- [x] 5.1 Server detail additions: lifecycle actions, resize and migration, volumes, ISOs, firewall, backups, console VNC (noVNC), notes, tags, configuration, graphs
- [x] 5.2 Server creation: template and ISO selection, plan selection, IP and VPC options
- [x] 5.3 Admin screens: media, storage, IP pools, DNS, VPC, firewall, backup destinations and plans, tasks, logs, monitoring, alerts, node groups, HA, imports, baremetal, load balancers, passthrough, plans, ACLs, API credentials, notices, email, branding, panel operations, recipes, hooks
- [x] 5.4 Account and security screens: second factors, LDAP and social login settings, sessions, password reset, SSO, API credentials, MCP configuration
- [x] 5.5 Hide ungranted controls and surface API refusals as errors

## 6. Verification

- [x] 6.1 Contract and integration tests for each provider trait over fakes and the mock
- [x] 6.2 API E2E tests for every new endpoint and each capability's edge cases
- [x] 6.3 Browser tests for the new screens and the permission-hidden controls
- [x] 6.4 Live check on the node for media, storage, lifecycle, migration, and VNC against Incus
- [x] 6.5 `just verify` green and `openspec validate --all --strict` green
