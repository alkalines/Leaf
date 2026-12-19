# Proposal

## Why

The panel works, but its interface reads as generic template UI: default shadcn styling, translucent blurred headers, tinted metric cards with colored icon chips, pill badges, oversized and mixed corner radii, and verbose copy. It is noisy to scan and does not look like a deliberate hosting panel. This change establishes a minimal, flat, typographic visual base that every screen inherits, so later work builds on one consistent language instead of one-off styles.

The administration navigation has also outgrown its categories: Servers and DNS sit under Infrastructure, OS Templates, ISOs, and Media Groups have their own Media category, settings are split across System and Panel, Access mixes users and organizations with role management, and there is no place for Monitoring or Billing. Reorganizing the administration area around its domains gives every screen one home and reserves explicit space for areas still under construction.

## What Changes

- **Visual language:** neutral grayscale surfaces separated by 1px borders, one brand accent reserved for primary actions and selection, semantic color (`success`, `warning`, `info`, `destructive`) reserved for status indicators and key values, opaque chrome, and one radius and type scale.
- **Shared primitives:** restyle `PageHeader`, `Surface`, `SettingsGroup`, `SettingsRow`, `EmptyState`, and `StatCard` to a compact, flat, bordered style. Metric cards stay neutral and carry tone only on the value and status detail.
- **Shells:** flat opaque sidebar and header on the same neutral surface as the page, separated by borders; remove translucent blur and the admin badge pill.
- **Base components:** bring the shared `components/ui` components (button, badge, card, input, select, dialog, dropdown, table, tabs, empty) onto the same tokens. Badges become compact status labels instead of filled pills.
- **Motion and copy:** keep brief opacity/color feedback only; remove decorative slide and zoom animations. Tighten copy so labels name the thing and descriptions state what the control does, with no marketing prose.
- **Design contract for agents:** add a normative `docs/agents/interface-design.md` (token roles, allowed primitives, forbidden utilities, composition rules, review checklist), reference it from `AGENTS.md`, and enforce the forbidden-utility list with a lint guard wired into `just lint` so future agents cannot drift back to the old styling.
- **Admin information architecture:** replace the admin categories with Infrastructure (Network, Firewalls, Storage with mounts, Nodes, Backups, Databases), Monitoring (Monitoring placeholder, Activity Logs, Health, Webhooks), Servers (VMs, Containers placeholder, Eggs, Operating Systems), Directory (Users, Organizations), Settings (Panel Settings, Virtualization Settings, Container Settings placeholder, Access Controls), and Billing (sidebar mock: Invoices, Expenses, Products, Payment Gateways, Custom Integrations), with no root navigation links. Activity Logs unifies the activity feed, operations, audit log, and panel logs under Monitoring, Mounts live in Storage, and the Extensions management screen is deferred to the `add-agent-access` change.
- **Server area:** split the normal servers area into virtual machine and container lists, and replace the server detail tab bar with a server-scoped sidebar and routed pages: Console (index, console only, with VNC/Serial switch for VMs), Monitoring (stacked usage charts with range selector), Activity Log, Firewall, Access Control, Server settings, plus Rescue for VMs. The server sidebar drops the normal Servers and Settings links, shows four live usage tiles under the server name, and a container has no Containers page.
- **To-be-constructed areas:** declared placeholders for Monitoring, Containers, Container Settings, and Billing render an inert empty state with no API calls or controls and are permission-gated.
- **Servers category:** VMs lists VM servers, Containers and Docker Images are placeholders, and Operating Systems combines OS Templates and ISOs in one screen with Media Groups managed in a dialog and a data grid showing OS artwork (automatic, generic fallback, media group override).
- **Settings category:** Panel Settings merges general and panel settings, Virtualization Settings merges plans, VirtAI, recipes, and clustering, Container Settings is a placeholder, and Access Controls manages admin roles and permissions only; organization roles stay in organization settings, and Extensions is deferred to `add-agent-access`.
- **Network IP groups and per-location DNS:** Network manages IP groups with name, address family, gateway, netmask, nameservers, node/region scope, and address entry by first-to-last range (filling gaps) or manual add, so gateway and DNS follow the server's location; DNS management folds into Network and is no longer a separate section.
- **Out of scope:** detailed node-exporter monitoring collection and history are planned in the separate `add-node-monitoring` change; the server Monitoring page and sidebar usage tiles use mock data until that lands. Container and Docker image (egg) behavior comes from `add-pelican-parity`; billing behavior is a future change and only its sidebar mock is planned here.

## Capabilities

### Modified Capabilities
- `interface`: adds the minimal visual language, concise copy, and server-scoped navigation requirements, updates the shared interface primitives, administration shell categories, page-level navigation, and data-grid identity for operating systems.
- `admin-console`: replaces the administration navigation categories, defines the to-be-constructed placeholder policy, unifies Activity Logs under Monitoring, folds Mounts into Storage, defers Extensions to `add-agent-access`, and updates the Servers, Settings, Directory, Network, Monitoring, Billing, and Audit Logs screens.
- `servers`: splits the server lists by kind, replaces the server tabs with routed pages and Server settings, and adds the Monitoring page with stacked usage charts and matching sidebar usage tiles.
- `console`: moves the console to the server index and adds the VM VNC/Serial switch.
- `audit-logs`: adds the server-scoped audit feed, the server Activity Log page, and the Audit Logs section inside the admin Activity Logs screen.
- `ip-management`: extends IPv4 pools into IP groups with nameservers, node/region scope, and range or manual address entry.
- `images`: uses distribution artwork automatically in the Operating Systems grid with a generic fallback.
- `isos`: adds media group artwork overrides and organization visibility.

## Impact

`frontend/src/index.css`, `frontend/src/components/interface/*`, `frontend/src/components/ui/*`, `frontend/src/components/admin/*`, screens under `frontend/src/routes`, `frontend/src/features/*`, `docs/agents/interface.md`, `docs/agents/interface-design.md`, `AGENTS.md`, `frontend/package.json`, the interface-style lint guard, backend crates for IP groups and media group artwork, the generated client, and the frontend, backend, and E2E tests that assert on the affected navigation, routes, and forms. No monitoring collection or billing backend.
