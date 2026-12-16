# Proposal

## Why

Leaf currently covers accounts, sessions, servers, nodes, provisioning, console, and the HTTP API for VMs, containers, and game servers. Virtualizor covers the day-to-day operations of a VPS provider that Leaf still lacks: a template and ISO library, rebuild, clone, rescue, resize, and migration; volumes and storage pools; IP pools, DNS, VPC, firewall, and bandwidth control; backups and restore; clustering and HA; monitoring and tasks; imports; baremetal; load balancers; passthrough devices; Docker and in-VPS tools; plans; API credentials; admin ACLs; branding; and panel operations. Closing that gap makes Leaf usable by the same audience without leaving the panel for routine VM fleet administration.

## What Changes

- **VM lifecycle and capacity:** rebuild or reinstall the OS from a template; clone stopped or live servers; rescue mode; lock and unlock; self-shutdown; hostname and root password changes; boot order, secondary CD-ROM, CPU topology, pinning, mode, NUMA, and other advanced VM settings; notes and tags; OS reinstall limits; vertical scaling of CPU, memory, and disk; plan upgrades; live and offline migration; disk migration; QCOW2 migration.
- **Images, ISOs, and storage:** OS template catalog and browser; create a template from a server; add and edit templates and distributions; image selection at creation; ISO library for administrators and end users; add ISO by URL, download, edit, delete; attach primary and secondary CD-ROM; boot from ISO; media groups; storage pools and servers; orphaned disks; per-server disk listing; disk overview; SMART and RAID health.
- **Networking:** IPv4 and IPv6 pools and subnets; IP assignment and release; reverse DNS; PowerDNS servers, zones, and records; DNS plans; domain forwarding; VPCs with subnets, security groups, NAT gateways, peering, and network monitoring; firewall plans for administrators and end users; per-server firewall and server firewall; CSF and native firewall integration; monthly bandwidth limits, usage, reset, overuse suspension, and network speed caps; MAC anti-spoofing.
- **Backups and recovery:** backup servers and backup plans; manual and scheduled backups; full, incremental, differential, and chain rotation; local and remote destinations (SSH, S3, Dropbox, Google Drive, OneDrive); restore; backup history; database backup; backup of the panel database.
- **Fleet operations:** master and slave clustering; hypervisor groups and regions; server groups; high availability; hypervisor sync and DHCP rebuild; hypervisor terminal and SSH; task queue with history, cancellation, and bulk operations; activity, VPS, user, login, IP, and API logs with rotation; monitoring of server load, utilization, services, and alerts; CPU-threshold auto-suspension; performance graphs; recipes and extension hooks.
- **Platforms and workloads:** imports from SolusVM, Proxmox, OpenVZ, Xen, XenServer, KVM, and VMware, plus VPS backup import; baremetal datacenters, floors, racks, servers, proxy servers, provisioning, power, ISO attach, console, health, and keypairs; HAProxy load balancers with SSL certificates and member servers; USB and GPU passthrough; VirtAI assistant settings with bring-your-own-key; Docker and Podman manager, web terminal, file manager, SFTP, control-panel installers, and Webuzo applications.
- **Panel and access:** VPS plans, user plans, DNS plans, backup plans, and firewall plans; administrator ACL with per-action permissions; administrator and end-user API credentials with IP allowlists, API logging, MCP configuration with per-tool permissions, and CLI; user notices, mail to user, email settings, and email templates; whitelabel branding, themes, languages, and dark mode; hostname, updates, license information, server information, maintenance mode, service restart, kernel configuration, SSL certificates, support access, phpMyAdmin, database backup and repair, universal search, and multi-virtualization settings; TOTP and email second factors, LDAP authentication, social login, login throttling, single sign-on, user session management, and password reset.
- **HTTP and UI:** endpoints and screens for every capability, with permission checks derived from the session and admin ACLs.

## Capabilities

### New Capabilities

- `vm-lifecycle`: rebuild, clone, rescue, lock, self-shutdown, hostname and root password, advanced VM configuration, notes and tags, and OS reinstall limits.
- `vm-resize`: vertical scaling of CPU, memory, and disk, and plan upgrades.
- `vm-migration`: live and offline server migration, disk migration, and QCOW2 migration.
- `images`: OS templates, template browser, template creation from a server, distributions, and image selection.
- `isos`: administrator and end-user ISO library, URL import, download, and CD-ROM attachment.
- `volumes`: extra disks created, attached, resized, and removed on a server.
- `storage`: storage pools, storage servers, orphaned disks, per-server disk listing, and disk and RAID health.
- `ip-management`: IPv4 and IPv6 pools and subnets, IP assignment, reverse DNS, and MAC anti-spoofing.
- `dns`: PowerDNS servers, zones, records, reverse zones, DNS plans, and domain forwarding.
- `vpc`: virtual private clouds, subnets, security groups, NAT gateways, peering, and network monitoring.
- `firewall`: administrator and end-user firewall plans, per-server firewall, server firewall, CSF, and native firewall.
- `bandwidth`: monthly bandwidth limits, usage, reset, overuse suspension, and network speed caps.
- `backups`: backup servers, plans, creation, rotation, remote destinations, restore, history, and database backup.
- `clustering`: master and slave nodes, hypervisor groups, server groups, high availability, sync, DHCP rebuild, and hypervisor access.
- `monitoring`: server load, utilization, services, alerts, CPU-threshold auto-suspension, and performance graphs.
- `tasks`: asynchronous task queue, history, cancellation, and bulk operations.
- `audit-logs`: administrator, server, user, login, IP, and API logs, with rotation.
- `recipes`: post-install recipes and extension hooks.
- `imports`: imports from SolusVM, Proxmox, OpenVZ, Xen, XenServer, KVM, and VMware, and VPS backup import.
- `baremetal`: datacenters, floors, racks, baremetal servers, proxy servers, provisioning, and hardware operations.
- `load-balancer`: HAProxy load balancers, SSL certificates, and member servers.
- `passthrough`: USB and GPU passthrough devices.
- `workloads`: VirtAI assistant configuration, provider credentials, and per-user bring-your-own-key settings.
- `vps-tools`: Docker and Podman manager, web terminal, file manager, SFTP, control-panel installers, and Webuzo applications.
- `plans`: VPS, user, DNS, backup, and firewall plans.
- `admin-acl`: administrator action permissions with per-action rules.
- `api-credentials`: administrator and end-user API credential pairs, IP allowlists, API logs, MCP configuration with per-tool permissions, and CLI.
- `notifications`: user notices, mail to user, email settings, and email templates.
- `branding`: whitelabel branding, themes, languages, and dark mode.
- `panel-operations`: hostname, updates, license information, server information, maintenance, service restart, kernel configuration, SSL certificates, support access, phpMyAdmin, database backup and repair, universal search, and multi-virtualization settings.
- `panel-security`: TOTP and email second factors, LDAP authentication, social login, login throttling, single sign-on, user sessions, and password reset.

### Modified Capabilities

- `servers`: server record fields for hostname, OS template, notes, tags, lock, rescue, advanced configuration, and new states for rebuilding, cloning, migrating, resizing, and rescuing.
- `provisioning`: rebuild, clone, resize, migrate, rescue, template, ISO, volume, and backup operations through the node provider.
- `agent-protocol`: gRPC operations for templates, ISOs, volumes, rebuild, clone, resize, migrate, rescue, VNC, firewall, and backups.
- `console`: VNC and noVNC console, VNC password, console keymaps, and websocket proxy.
- `nodes`: hypervisor type, groups and regions, maintenance flag, SSH keys, and node-level terminal access.

## Impact

`backend/crates/domain/*`, `app/*`, `infra/*`, `http/*`, `node/*`, `bins/api`, `bins/worker`, `bins/agent`, the gRPC proto, database migrations, OpenAPI, and the frontend routes, features, generated client, and tests. New domain and app crates for images, storage, networking, backups, monitoring, tasks, and platform integrations. `docs/agents/base.md` and the capability map are updated when the change is archived.

Billing, invoices, resellers, cloud hourly billing, and KYC verification are out of scope because Leaf has no billing scope; they are listed here only to mark the Virtualizor surface that stays excluded.
