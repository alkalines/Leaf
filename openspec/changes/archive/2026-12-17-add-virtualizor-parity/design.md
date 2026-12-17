# Design

## Context

Leaf follows ports and adapters: `domain` holds entities, value objects, and ports; `app` holds services; `infra`, `http`, and `node/provider-*` are adapters; `bins/*` compose. The existing `InstanceProvider` port in `agent-core` covers create, delete, power, status, stats, and console, and `MockProvider`, `provider-incus`, and `provider-wings` pass its contract suite. The panel already owns nodes, servers, users, sessions, allocations, power actions, and the HTTP API.

This change extends that shape to the Virtualizor surface. It must not move business rules into the frontend, must keep `domain`/`app` free of `infra`/`http`/`sea-orm`/`axum`/`prost`, and must keep `node/*` independent of panel crates.

## Goals / Non-Goals

**Goals**

- Every capability in the proposal gets a domain model, an application service, ports, adapters, HTTP routes, and screens following the existing layer rules.
- The provider port grows in focused traits rather than one large trait, so a provider declares only what it serves and an unsupported operation returns an explicit error.
- Long operations use the existing job queue and surface as tasks with progress.
- Authorization derives from the verified session and the shared role permission vocabulary, never from client-supplied ids.

**Non-Goals**

- Billing, invoices, resellers, cloud hourly billing, and KYC verification (out of Leaf's stated scope; listed in the proposal only as excluded Virtualizor surface).
- Changing the Wings fork beyond the shim endpoints it needs.
- Replacing Incus or introducing a second hypervisor adapter in this change; Incus is the reference provider and the Mock provider covers the rest of the contract.

## Decisions

### Capability traits on the provider port

`InstanceProvider` stays the lifecycle core. The additional provider operations split by concern into separate traits in `agent-core`, each with its own contract suite and a default unsupported implementation:

- `MediaProvider`: template and ISO list/download/delete.
- `StorageProvider`: pool listing, volume create/delete/resize, disk resize, orphaned disk listing, SMART/RAID health.
- `LifecycleProvider`: rebuild, clone, rescue, resize (live and offline), migrate (live and offline), disk migrate, hostname, root password.
- `NetworkProvider`: firewall apply/remove, VPC subnet and tunnel config, DHCP rebuild, bandwidth metering, speed caps.
- `ConsoleProvider`: VNC session relay and password.
- `PassthroughProvider`: device list and attach/detach.

`ProviderRegistry` holds `Arc<dyn ...>` per trait and reports capability presence so the panel can answer 422 for unsupported operations before calling the node. `MockProvider` implements all traits to keep the contract suites runnable without a daemon; `provider-incus` implements them against Incus; `provider-wings` implements what game servers need.

### Operations, states, and tasks

New server states (`rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`) extend the existing `Server` state machine, and `restoring_backup` is reused from the parity change. Each transition is a method on the entity; invalid transitions return `DomainError::Conflict`. Operations that touch disks run as tasks with a type, subject, actor, status, progress, and result, processed in order per subject. The server's state is the single source of truth for what the UI shows; the task is the progress detail.

### Networking model

IP pools, IPv6 subnets, VPCs, subnets, security groups, NAT gateways, peering, firewall plans, and bandwidth limits live in domain crates under `domain/domain-networking` and `domain/domain-firewall`. The panel stores desired state and pushes it to nodes through `NetworkProvider`; nodes report actual state back on heartbeat. Allocation of a server's IPs and VPC addresses is a domain service that checks pool capacity and releases on deletion. PowerDNS and domain forwarding are separate adapters (`dns` ports) with a PowerDNS HTTP adapter and a local-zone fallback for development.

### Backups, images, and storage

Backup destinations are adapters behind a `BackupStore` port (local, SSH, FTP, S3, Dropbox, Google Drive, OneDrive, Backuply). The panel owns plans, rotation, and history; nodes produce and restore archives through `agent-protocol` backup operations. Templates and ISOs share a media model with a kind, source, node availability, and media groups; template creation from a server is a task that asks the node to capture the server disks and publish the result. Storage pools and volumes are panel records backed by node reporting; a provider that cannot report a pool marks its capacity unknown rather than guessing.

### Clustering, monitoring, and imports

Node groups, server groups, and HA are panel-side scheduling and failover logic over node heartbeat and a shared-storage check reported by nodes. Monitoring stores time-series samples written by the worker from heartbeat and metering data, queried by range; CPU-threshold auto-suspension evaluates samples in the worker and calls the existing suspend path. Imports are admin-driven tasks that read a source adapter's inventory and create servers referencing existing disks; each platform gets a source adapter behind an `ImportSource` port.

### Access, plans, and panel operations

Administrative authorization uses the shared role permission vocabulary from `overhaul-web-interface`: handlers take the `Actor` extractor and require an action permission, and root admin bypasses checks. Server subusers keep their finer-grained server permission set and are managed through the same admin permissions. Plans are resource and feature bundles referenced by servers and users, enforced in the domain services before any provider call. Administrator API credentials are hashed pairs with key id and secret shown once, with optional IP allowlist and logging metadata; user and organization API keys remain the bearer authentication surface owned by `overhaul-web-interface`. Panel settings (hostname, maintenance flags, support access, mail settings, and email templates) are stored in the shared `settings` table; branding and themes stay in `overhaul-web-interface`. Panel security ports LDAP authentication and login throttling onto the shared auth/session stack, and support access opens a timed support session that ends when the grant is revoked or expires. MCP is out of scope for this change. Panel operations (updates, maintenance, SSL, database tools, support access, universal search, multi-virtualization) live in a `panel` domain and app crate with its own HTTP module; maintenance mode is a middleware guard that refuses non-admin writes with 503.

### Frontend

Each new capability adds routes under `_app/` and admin sections under `_app/admin/`, with screens for the operations the API allows. Controls the caller lacks permission for are hidden, and server-side refusals render as errors. The generated client is regenerated from OpenAPI; no rule is implemented in React.

## Risks / Trade-offs

- **Provider coverage:** Incus exposes much of media, storage, migration, and VNC natively; Windows Hyper-V, Xen, and Proxmox specifics are out of the Incus path. Capability traits keep unsupported operations explicit instead of faking them.
- **Live operations:** live clone, live resize, and live migration depend on the provider; each returns 409/422 when unsupported, and the UI reflects the provider's capability.
- **Time-series volume:** monitoring samples grow without bound; retention and downsampling are configured, and pruning runs in the worker.
- **Imports and destructive panel tools:** database restore, template deletion, and imports are admin-only, confirmed, task-recorded, and logged; a failed import leaves no partial server record.

## Migration Plan

Migrations are additive: new tables for templates, ISOs, media groups, distributions, volumes, storage pools, storage servers, IP pools, IPv6 subnets, VPCs and their sub-tables, firewall plans and rules, backup destinations and plans, tasks, monitoring samples, alerts, administrator API credentials, plans, notices, email templates, recipes, hooks, import sources, baremetal hierarchy, load balancers, passthrough devices, and console sessions. Roles, role assignments, device sessions, API keys, settings, organizations, and identity providers come from `overhaul-web-interface`; this change adds only the `subusers` table and stores panel/LDAP settings in the shared `settings` table. Existing `servers`, `nodes`, `users`, and `allocations` gain nullable or defaulted columns so existing rows remain valid. Rollback drops the new tables and columns; no existing data is rewritten in place.

## Open Questions

- Whether the first implementation pass targets Incus only for the provider traits, with other hypervisors deferred to later adapters (recommended: yes).
- Whether baremetal and load balancer management ship in the same change or as follow-up changes once the VM lifecycle, media, storage, networking, and backup groups land (recommended: follow-up, keeping this change implementable in order).
