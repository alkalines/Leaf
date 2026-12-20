# Design

## Context

See `proposal.md` for motivation. Current state that shapes the approach:

- `frontend/src/index.css` carries the default shadcn neutral oklch palette, `--radius: 0.625rem`, and a separate `--sidebar` surface. Components mix `rounded-xl` (cards, stat cards, empty state), `rounded-lg` (buttons), `rounded-md` (nav items), and `rounded-4xl` (badges).
- `frontend/src/components/interface/primitives.tsx` renders `rounded-xl` surfaces, `StatCard` with tinted backgrounds (`bg-success/5`, `border-success/35`) and solid semantic icon chips, and an `EmptyState` with a boxed icon.
- Both shells use `bg-background/95 backdrop-blur` on the sticky header; the admin shell adds an uppercase "Admin" pill.
- `components/ui/*` are copied shadcn components with `shadow-md`/`shadow-lg` popovers and slide/zoom animations from `tw-animate-css`.
- `lib/branding.tsx` writes `--primary`, `--primary-foreground`, `--accent`, and `--accent-foreground` onto `:root` from installation branding, so those tokens are owned by branding and must stay the only accent colors.
- `frontend/src/components/admin/permissions.ts` defines five admin categories: Infrastructure (Nodes, Servers, Storage, Network, DNS, Firewall, Backups), Access (Users, Access Control, Organizations), Operations (Operations, Audit Logs), Media (OS Templates, ISOs, Media Groups), and System (General Settings, Platform, Clustering, Panel). Routes live under `frontend/src/routes/_app/admin/`.
- Behavior is pinned by `openspec/specs/interface/spec.md`, `openspec/specs/admin-console/spec.md`, `openspec/specs/themes/spec.md`, and component tests under `frontend/src/features/`.

## Goals / Non-Goals

**Goals:**
- One visual base owned by `index.css` tokens and the shared primitives, inherited by every screen.
- Flat, neutral, compact, typographic presentation; color only for status and key values.
- Fine-tuning happens on tokens (palette, radius, density) without touching screens.
- One administration information architecture: every screen has a domain category, placeholders are explicit and inert, and legacy routes redirect.
- Keep every functional behavior and existing test expectation about structure, roles, and copy meaning.

**Non-Goals:**
- Implementing detailed monitoring, containers/Docker images, or billing; those are placeholders here and owned by `add-node-monitoring`, `add-pelican-parity`, and a future billing change.
- Replacing shadcn, ReUI data grid, or the theme/branding providers.
- Adding a webfont, icon set, or chart dependency; ReUI chart components arrive with the monitoring change.
- Backend or API changes beyond IP groups and media group artwork.

## Decisions

### 1. Tokens own the visual language

Redefine `frontend/src/index.css`:

- Flat neutral surfaces: `--card` equals `--background` in both modes; `--sidebar` aliases `--background`; borders (`--border`) separate regions. Light borders around `oklch(0.9 0 0)`, dark around `oklch(1 0 0 / 12%)`.
- One radius scale: `--radius: 0.375rem`; controls and surfaces use `rounded-md` (6px), small elements `rounded-sm` (4px). Remove the duplicate `--radius-md` declaration and stop using `rounded-xl`/`rounded-4xl` in app components.
- `--primary` and `--accent` stay branding-owned; `--muted` remains the hover/selection surface. Semantic tokens (`--success`, `--warning`, `--info`, `--destructive`) keep their hue and are only applied to status text, status dots, and metric values.
- Type scale is Tailwind's default: page title `text-xl font-semibold tracking-tight`, section title `text-sm font-medium`, body `text-sm`, meta `text-xs text-muted-foreground`.

- **Why:** branding already overrides `--primary`/`--accent` at runtime; making the neutral base token-driven keeps the user's accent working and lets the design be tuned in one file.
- **Alternative rejected:** restyling each component with literal colors and radii. It fragments the language and breaks branding.

### 2. Primitives are restyled once

- `Surface`: `rounded-md border bg-card` with no shadow.
- `PageHeader`: title `text-xl`, optional description, actions right-aligned; drop decorative eyebrow unless a screen needs it.
- `SettingsGroup` / `SettingsRow`: tighter vertical padding (`py-3`), `divide-y` separators at full border token.
- `EmptyState`: neutral icon in a muted square, `rounded-md` container, no tinted fill.
- `StatCard`: neutral card (`border-border bg-card`); tone colors the value text and a small icon, not the card background or border.

- **Why:** every screen composes from these; changing them propagates the base without touching routes.
- **Alternative rejected:** adding new "minimal" variants alongside the old ones. Two competing styles are what produced the inconsistency.

### 3. Shells are opaque and flat

Replace `bg-background/95 backdrop-blur` with solid `bg-background` on both headers, keep the sticky behavior and border. Sidebar uses the page background token with a border; remove the admin "Admin" pill in favor of muted text. Footer stays a bordered strip.

- **Why:** translucent blurred bars are the clearest template-UI signal and hurt text contrast over scrolling tables.
- **Alternative rejected:** keeping blur only on the admin shell. Both shells must read as one product.

### 4. Base components follow the tokens

- `button`: `rounded-md`, compact heights (28/32/36), no translate-on-active; primary uses `bg-primary`, outline uses border + `hover:bg-muted`, destructive uses `text-destructive` with border instead of a tinted fill.
- `badge`: compact status label (`rounded-sm border px-1.5 text-xs font-medium`) with semantic text/border per status; no filled pills.
- `card`: `rounded-md`, no shadow.
- Overlays (`dialog`, `alert-dialog`, `dropdown-menu`, `select`, `popover`): flat surface with `border` and at most a subtle shadow for floating layers; animations reduced to opacity fade (no slide/zoom).
- `table`: muted header row, 1px row separators, no zebra striping.
- ReUI data grid: map its surface variables to the neutral tokens instead of editing the generated component internals.

- **Why:** screens use these components directly; leaving them on default shadcn styling reintroduces the old look.
- **Alternative rejected:** overriding styles per screen. It drifts immediately.

### 5. Copy is tightened in place

Sweep screen titles, descriptions, and empty states to remove filler and duplicated labels; keep field labels and helper text that explain behavior. No change to routes, form fields, or actions except the navigation reorganization below.

- **Why:** the spec makes copy part of the visual language; short text is most of what makes a panel feel calm.

### 6. Verification is behavior-first

- Existing component tests (`bun run test`) must stay green; update only assertions that pinned the old visual structure (e.g., tinted stat card expectations) with the new neutral behavior, and update navigation tests for the new categories.
- `bun run lint` and `just verify` gate the change.
- Visual check in a browser at desktop and narrow widths in light and dark, covering dashboard, servers, settings, admin categories, placeholders, Operating Systems, and Network.
- Because styling is not unit-testable, the guard against drift is the token + primitive ownership rule in the agent design contract (Decision 7), enforced by a lint check.

### 7. Agent-facing design contract in `docs/agents/interface-design.md`, enforced by lint

Other agents must be able to follow the language without reading this change. The contract is a normative, short document that stays after archive:

- Token roles: neutral surface tokens (`background`, `card`, `sidebar`, `border`, `muted`), branding-owned `primary` and `accent`, and semantic tokens allowed only on status and key values.
- Allowed primitives and when to use each (`PageHeader`, `Surface`, `SettingsGroup`/`SettingsRow`, `EmptyState`, `StatCard`, `Badge` status labels).
- Forbidden utilities: `backdrop-blur*`, `bg-gradient*`, `rounded-xl`/`rounded-2xl`/`rounded-3xl`/`rounded-4xl` in app components, `shadow-*` outside floating overlays, tinted semantic backgrounds such as `bg-success/5`, and `bg-clip-text`/`text-transparent`.
- Composition rules: one bordered surface per region (no nested cards), color only for status and key values, no page-level tabs, copy rules from the concise-copy requirement.
- Review checklist an agent runs before finishing a screen.

`AGENTS.md` names the minimal visual language as mandatory in Conventions and adds the document to Read before, so every agent loads it before touching a screen. The forbidden-utility list is enforced by the `leaf/interface-style` Oxlint rule in `frontend/scripts/oxlint-plugin-leaf.ts` and, for CSS, by `frontend/scripts/check-interface-style-css.ts` using PostCSS with the shared patterns in `frontend/scripts/interface-style-rules.ts` (both run by `bun run lint`, hence `just lint` and `just verify`), with an explicit per-line escape comment (`// interface-style: allowed — reason` in TS/TSX, `/* interface-style: allowed — reason */` in CSS) for legitimate exceptions such as floating overlays. This is a lint check, not a unit test: scanning source text is lint's job, and the OpenSpec spec stays behavior-only per the repository rules.

- **Why:** prose rules drift and `design.md` is archived with the change; a normative doc plus a machine check is what makes other agents strictly follow the language.
- **Alternative rejected:** putting the rules in `openspec/specs/interface/spec.md`. Implementation choices belong in agent docs and design, never in a behavior spec.

### 8. Administration navigation model

Replace `ADMIN_CATEGORIES`/`ADMIN_SECTIONS` in `frontend/src/components/admin/permissions.ts` and restructure routes under `frontend/src/routes/_app/admin/`:

| Category | Section | Route | Permission gate |
|---|---|---|---|
| Infrastructure | Network | `/admin/network` | `network list`, `ip-pool list` |
| Infrastructure | Firewalls | `/admin/firewall` | `firewall list` (placeholder) |
| Infrastructure | Storage | `/admin/storage` | `storage list`, `volume list`, `mount list`, `mount view` |
| Infrastructure | Nodes | `/admin/nodes` | `node list` |
| Infrastructure | Databases | `/admin/databases` | `database list`, `database view` |
| Monitoring | Monitoring | `/admin/monitoring` | `monitoring view` (placeholder) |
| Monitoring | Activity Logs | `/admin/activity-logs` | `log list`, `log view`, `monitoring view` |
| Monitoring | Health | `/admin/health` | `health view` |
| Monitoring | Webhooks | `/admin/webhooks` | `log list` (placeholder) |
| Servers | VMs | `/admin/servers/vms` | `server list` |
| Servers | Containers | `/admin/servers/containers` | `root admin` (placeholder) |
| Servers | Eggs | `/admin/eggs` | `egg list`, `egg view` |
| Servers | Operating Systems | `/admin/servers/operating-systems` | `media list` |
| Servers | Backups | `/admin/backups` | `backup list` |
| Directory | Users | `/admin/users` | `user list` |
| Directory | Organizations | `/admin/organizations` | `organization list` |
| Settings | Panel Settings | `/admin/settings` | `settings view`, `settings list`, `notice list` |
| Settings | Authentication | `/admin/settings/authentication` | `sso list`, `sso view`, `sso create`, `sso update` |
| Settings | Mail | `/admin/settings/mail` | `email list`, `email view`, `settings view`, `settings list` |
| Settings | Backup Settings | `/admin/settings/backups` | `backup list` |
| Settings | Virtualization Settings | `/admin/settings/virtualization` | `plan list`, `recipe list`, `panel view`, `clustering list`, `import list`, `baremetal list`, `load-balancer list`, `passthrough list`, `node list` |
| Settings | Container Settings | `/admin/settings/containers` | `settings view`, `settings list` |
| Settings | Limits & Security | `/admin/settings/limits` | `settings view`, `settings list`, `panel view`, `panel update` |
| Settings | API Credentials | `/admin/settings/api-credentials` | `api-credential list` (placeholder) |
| Settings | Access Controls | `/admin/settings/access-controls` | `role list` |
| Billing | Invoices | `/admin/billing/invoices` | `root admin` (placeholder) |
| Billing | Expenses | `/admin/billing/expenses` | `root admin` (placeholder) |
| Billing | Products | `/admin/billing/products` | `root admin` (placeholder) |
| Billing | Payment Gateways | `/admin/billing/payment-gateways` | `root admin` (placeholder) |
| Billing | Custom Integrations | `/admin/billing/integrations` | `root admin` (placeholder) |

- The category formerly named Access is renamed **Directory**: it contains only Users and Organizations; admin role management moves to Settings > Access Controls.
- Activity Logs is a section of Monitoring and Audit Logs is not a root link outside every category.
- Old paths redirect to their new homes: `/admin/servers` -> `/admin/servers/vms`, `/admin/media/templates|isos|groups` -> `/admin/servers/operating-systems`, `/admin/dns` -> `/admin/network`, `/admin/panel` -> `/admin/settings`, `/admin/platform` and `/admin/clustering` -> `/admin/settings/virtualization`, `/admin/access` -> `/admin/settings/access-controls`, and `/admin/networking`/`/admin/volumes` keep their existing redirects.
- Route files for `/admin/servers` and `/admin/settings` become layout routes with an `index` redirect and child routes, matching TanStack file routing.
- Placeholders carry `root admin` until their owning capability defines a permission; Monitoring uses the existing `monitoring view` permission. This keeps every navigation entry permission-gated without inventing permissions ahead of the API.
- **Why:** the sidebar should mirror the product's domains: low-level infrastructure, servers, monitoring, identity, configuration, billing, and audit.
- **Alternative rejected:** keeping the old categories and only relabeling sections. The mixed placement (Servers/DNS under Infrastructure, roles under Access, media in its own category) is the problem being fixed.

### 9. To-be-constructed areas are inert placeholders

Add a shared `AdminPlaceholder` built on `EmptyState` in `components/admin/common.tsx`: icon, title naming the area, one sentence stating it is under construction, and no controls or API calls. Use it for Monitoring, Containers, Docker Images, Container Settings, and every Billing section.

- Monitoring: the placeholder is the only Monitoring surface in this change; the detailed node-exporter monitoring, history, and charts are planned in the separate `add-node-monitoring` change. Existing Operations (tasks and alerts) stays reachable under Monitoring.
- Containers, Docker Images, and Container Settings: owned by `add-pelican-parity`; the placeholder disappears when that change lands.
- Billing: only the sidebar mock is planned; the future billing change replaces the placeholder routes.
- The "no control without a backend" rule gains an explicit, narrow exception for declared placeholders: they render only an empty state, make no API calls, and expose no controls. Every placeholder is listed in the admin-console spec and is removed or replaced when its capability lands.
- **Why:** the user wants the navigation skeleton visible now without faking behavior or calling missing endpoints.
- **Alternative rejected:** hiding the future sections until their backends land. That loses the agreed information architecture and makes the sidebar churn twice.

### 10. Servers category and Operating Systems

- VMs (`/admin/servers/vms`) renders the existing admin servers data grid filtered to VM servers; with containers absent today it lists every server.
- Containers and Docker Images are placeholders until `add-pelican-parity` delivers containers and eggs.
- Operating Systems (`/admin/servers/operating-systems`) combines OS Templates and ISOs as stacked sections in one screen (no page-level tabs). Media Groups are managed from a dialog opened on the page, not a navigation section.
- The Operating Systems data grid uses the shared ReUI `DataGridCard`; its identity column shows operating-system artwork instead of a user avatar:
  1. Media group artwork override, when the template or ISO belongs to a media group with an override.
  2. Distribution logo/artwork, chosen automatically from the template's distribution.
  3. A generic OS fallback image.
- Backend additions: expose distribution artwork (already part of the distribution model per `images` spec) and add an optional artwork override to media groups (per `isos` spec); regenerate the OpenAPI client with `just gen-api`.
- **Why:** templates and ISOs are both operating-system media, and Media Groups are a visibility/organization concern, not a top-level admin domain.
- **Alternative rejected:** keeping three Media sections. The user explicitly folded them into Operating Systems with Media Groups as a dialog.

### 11. Settings category

Rename System to Settings and reduce it to four sections:

- **Panel Settings** (`/admin/settings`): branding, appearance, display and navigation, and language settings as stacked groups under one Save button, plus the notices table. LDAP, operations, maintenance, update controls, dashboard update entry, login throttling, backup throttling, captcha, rate limits, allocation and client settings, search, API credentials, and the removed Platform sections are not on this screen. No page-level tabs.
- **Authentication** (`/admin/settings/authentication`): panel-wide social OAuth and OIDC providers plus the LDAP directory card, with organization-scoped SSO providers excluded and managed in organization settings. `/admin/settings/social-logins` redirects here.
- **Mail** (`/admin/settings/mail`): SMTP configuration stays a to-be-constructed placeholder over a blurred inert table; mail notification toggles and email templates remain configurable below it.
- **Virtualization Settings** (`/admin/settings/virtualization`): recipes and clustering as stacked sections: recipes, node groups, server groups, imports, baremetal, load balancers, and passthrough devices; VPS plans, user plans, and VirtAI are removed.
- **Container Settings** (`/admin/settings/containers`): allocations, client and server behavior, and the file edit limit in MB; random database host is removed.
- **Limits & Security** (`/admin/settings/limits`): Container limits, Login security, Activity, Maintenance, and Notifications cards. Saving persists the container limits, login security, and activity fields with the login throttle; Maintenance toggles immediately with no update controls or update requests; Notifications is an inert placeholder owned by `add-server-notifications`.
- **API Credentials** (`/admin/settings/api-credentials`): inert to-be-constructed placeholder for the future API system planned in `add-api-access`.
- **Access Controls** (`/admin/settings/access-controls`): the current admin Access Control screen (admin roles, permissions, node restrictions, role assignment). Organization roles stay in organization settings (`/organization/$slug/roles`), not in the admin Settings category.
- **Why:** settings pages are configuration, not a catch-all System bucket; separating admin roles from organization roles matches the two authorization scopes.
- **Alternative rejected:** keeping Platform and Clustering as top-level sections. The user specified Settings contains only those four sections.

### 12. Network IP groups and per-location DNS

- The Network section (`/admin/network`) owns IP Groups, pool addresses, and IPv6 subnets as stacked sections; `/admin/dns` and `/admin/networking` redirect to `/admin/network`. DNS servers, DNS plans, zones, records, domain forwarding, VPCs, security groups, reverse DNS (PTR), and the server-create VPC selector are removed from the interface. DNS is no longer a separate Infrastructure section. The replacement domain name server records and reverse DNS capability is planned in the active `add-domain-name-server-records` change, and the old DNS/VPC/security-group endpoints stay in the backend until then.
- The IP Group form has: name, address family (IPv4/IPv6), gateway, netmask/prefix, nameserver 1 and optional nameserver 2, node/region scope, and an address entry mode:
  - **Range:** First IP and Last IP; the panel adds every missing address between the endpoints, skipping addresses already present (fills gaps) and rejecting inverted or out-of-subnet ranges. Apply the existing 5000-address generation cap to IPv6 ranges.
  - **Manual:** add a single IP address at a time.
- An IP group is associated with nodes (or node groups/regions); server provisioning selects the group matching the server's node/region, so the server receives that location's gateway, netmask, and nameservers. This is the per-region DNS optimization the user described.
- Backend: extend the IP pool domain/app/HTTP resource (still internally `ip-pools`) with create/update fields for nameservers, nodes/server groups, and range-add (`POST /api/v1/ip-pools/{id}/addresses/range` with first and last); keep individual add. The UI labels the resource "IP Groups".
- **Why:** a single global DNS/gateway setting is wrong on a multi-node, multi-region fleet; IP groups carry the local network parameters.
- **Alternative rejected:** a separate global DNS setting or a UI-only range filler that loops one request per address. A range endpoint is atomic and idempotent for large ranges.

### 13. Server-driven admin data grids with sheet forms

Replace the two client-side grid shells (`DataGridCard` and the read-only `DataTable` in `features/admin/kit.tsx`) with one admin `ResourceTable` that reads a server page instead of a fully-loaded array. The table is a client of the resource's own endpoint; there is no generic `/api/query` endpoint.

- **Dedicated endpoints:** each list screen passes a typed query function that calls its resource's endpoint (for example `GET /api/v1/users`, `GET /api/v1/nodes`, `GET /api/v1/admin/servers`) with `page`, `per_page`, `search`, and resource filters. The frontend never composes an ad-hoc query language or calls another resource's route.
- **Query contract:** `http-core` exposes a `SearchPageQuery` (`page`, `per_page`, `search`) whose `IntoParams` derive is declared in each list route's `utoipa::path` `params(...)`, so the generated OpenAPI client carries the parameters. `per_page` keeps the existing default of 25 and cap of 100; `search` is trimmed and matched case-insensitively.
- **Security checkpoints stay per endpoint:** every list route keeps its permission extractor (`actor.require(Permission::…)`), its visibility scoping (owner, organization, node visibility), and its audit context. Search filters only rows already inside that scope, so a search term cannot widen what the caller may see. Sorting, where offered, uses an explicit column allowlist per endpoint.
- **SQL push-down:** the persistence adapters apply `LIMIT`/`OFFSET` and the search predicate in the query and return the total with the rows, so the database does the work instead of the HTTP layer slicing a fully loaded vector. Routes that still slice in memory stay correct but move to the pushed-down repository method.
- **Row actions and sheets:** rows render a `…` `DropdownMenu` (the existing `UserRowActions` pattern) with the permitted actions and Delete last, guarded by the shared `AlertDialog`. Create and Edit open a side `Sheet` (new shadcn primitive on the same `radix-ui` Dialog package) from an Add button in the list header; the always-visible inline `FormRow` stacks are removed.
- **Stable columns:** screens memoize their `columns` array with `useMemo`. TanStack Table v9 re-models rows whenever the column array identity changes, which remounts row DOM and drops focus; a stable reference keeps rows in place across unrelated re-renders.
- **Why:** the current screens fetch the whole collection, ignore the response `meta`, and silently show only the first 25 rows; moving paging, search, and totals to each resource's endpoint fixes the truncation and keeps authorization in the backend where the rules live.
- **Alternative rejected:** a generic query endpoint that takes table, fields, and filters. It concentrates authorization in one dispatcher and invites scope leaks; dedicated endpoints keep each permission and visibility check beside the resource it protects.
- **Verification:** component tests drive the mocked HTTP surface and assert the requests carry `page`, `per_page`, and `search` and that the grid renders the server total; backend router tests assert search stays within the caller's scope; `just verify` gates the change.
- **Query strings:** list query structs that flatten `SearchPageQuery` (`AdminListQuery`, `ListQuery`, `TemplateQuery`, `TaskQuery`) receive flattened values from `serde_urlencoded` as strings, so `SearchPageQuery` parses `page` and `per_page` from their string form; direct and flattened list routes both accept `?page=1&per_page=50`.
- **Loading state:** while a grid's first page loads, `ResourceTable` shows skeleton rows capped below the page size, a skeleton cell per column, and skeleton pagination controls instead of a spinner; later pages and searches keep the previous rows visible while refetching.

### 14. Server area: kind lists and a server-scoped sidebar

The normal servers area splits into `/servers/vms` (kind `vm`) and `/servers/containers` (kind `container`), with `/servers` redirecting to `/servers/vms`. The normal sidebar's Servers entry becomes a collapsible category listing Virtual machines and Containers, mirroring the administration category pattern. Each list calls `GET /api/v1/servers?kind=...`, drops the kind column and filter, and fixes the kind in the creation dialog; the API keeps its `kind` filter and `game` kind for the Pelican-parity change, but the two lists do not offer game creation until that surface exists.

Opening a server replaces the normal sidebar with a server-scoped sidebar chosen from the server's kind: brand link, Back to servers, server name and status, a dynamic power button group, four live usage tiles (CPU, RAM, Disk usage, Network in/out) below the power controls, page links, and the organization switcher. The server sidebar does not repeat the normal Servers and Settings links. `_app.tsx` selects the `ServerShell` from the pathname, matching how it selects `AdminShell`; `ServerShell` reads the server through the same `keys.server(id)` query the layout uses, so the shell and page share one fetch. `_app/servers/$serverId.tsx` becomes a layout route that owns only loading and error handling and the child `<Outlet />`; the server header (name, status badges, and power button group) moves to the Console page, while the sidebar carries the same power button group below the server name and status.

- **Power button group:** `ServerPowerActions` renders a shadcn `ButtonGroup` driven by the server status and the latest power action from `GET /api/v1/servers/{id}/power-actions`. A stopped server shows Start with a play icon; a running server shows Stop with a pause icon and Restart; a stop action still `requested` turns the control into a destructive Kill button. Controls are equal width and use the neutral outline style; only Kill is destructive. While a power action is requested, the history query polls every second until it settles, then refreshes the server query, so the state follows the API. Suspended servers and operation states offer no power controls.

Server pages are routes, not tabs:

| Route | Page | Kind |
|---|---|---|
| `/servers/$serverId` | Console (index: console only) | all |
| `/servers/$serverId/monitoring` | Monitoring (stacked CPU, RAM, Disk usage, Network in/out charts with range selector) | all |
| `/servers/$serverId/activity` | Activity Log | all |
| `/servers/$serverId/network` | Network (Firewall and Allocations sections) | all |
| `/servers/$serverId/access-control` | Access Control | all |
| `/servers/$serverId/storage` | Volumes & Disks (one ResourceTable) | all |
| `/servers/$serverId/backups` | Backups (ResourceTable, restore, create sheet) | all |
| `/servers/$serverId/settings` | Server settings (Server details, SFTP Credentials, Notifications placeholder, Danger zone) | all |
| `/servers/$serverId/rescue` | Rescue | VM |

Kind-only routes redirect to the server's Console when opened on the wrong kind. A container has no Containers page. Firewall and Allocations share the `/servers/$serverId/network` page as stacked cards without tabs: the Firewall card renders only for callers with full server access and the Allocations card only for callers with `allocation.read`, and the sidebar entry appears when the caller holds either permission; the Firewall card carries its mode button group and Disable firewall action in its card header. Volumes, disks, and mounts share the `/servers/$serverId/storage` page in one `ResourceTable` fed by the server volumes, disks, and mounts endpoints: volumes are requested only for callers with full server access, disks only when the caller also holds `storage view`, and mounts only when the caller holds `mount.read`; the page accepts mount-only subusers and lists mounts alone for them. Mount rows show the mount paths and read-only state, a caller with `mount.update` attaches a mount from the header action and detaches one from its row actions with confirmation, and volume rows keep their Detach action. Backups live on `/servers/$serverId/backups` in a `ResourceTable` over the server backup history, with a Restore row action and a Create backup sheet for callers permitted to manage backups. Server settings shows the Server details card (name, description stored as notes, tags, Save), the SFTP Credentials card (IP, Username, and Password boxes with Username and Password blurred until credentials exist, a URL box with a side Connect to SFTP button, masked by default, and a card header ButtonGroup with a loop-icon Generate/Regenerate button and an eye-icon Show/Hide toggle), the to-be-constructed Notifications card for callers holding `log list` between SFTP Credentials and the Danger zone card (the webhook ResourceTable keeps its card header visible and blurs its data rows under a To be constructed empty state), and the Danger zone card (Suspend/Unsuspend and confirmed Delete); all other settings sections are removed from the interface for now. The backend adds `GET /servers/{id}/sftp/credentials` returning the caller's decrypted credential or null so the SFTP card can show and connect after a reload; the frontend calls it through the configured client until `just gen-api` refreshes the generated SDK. Cloning is an administrator operation in the API until the `add-user-server-clone-migration` change lands, migration remains administrator-only, and both are absent from Server settings. The Firewall, Allocations, Mounts, Notifications, Transfers, and Webhooks pages are removed from the sidebar and routes; Transfers is deferred to `add-server-transfers` and the unified notification system to `add-server-notifications`. Rescue becomes the VM-only page. Subusers is relabelled Access Control in the interface while the API keeps `/servers/{id}/subusers`.

The Console page is only the console: the old Overview live usage chart and specification summary are removed from it. The Console page fills the server shell: the shell drops its content width cap on the console route, the console card stretches to the remaining viewport height, and the terminal host grows with it, refitting xterm on container resize; other server pages keep the capped content width. The page opens with a Console page header carrying the power button group, then a three-column details grid with Name, Status, primary Address from the server allocations, CPU, Memory, and Disk usage, then the console panel. The console panel has its own header with the server name, status badge, and copy and download actions for the captured terminal output, a VNC/Serial switch for VMs instead of the output actions, and the command prompt row inside the panel at the bottom. The panel keeps an in-memory console scrollback per server, capped at 128 KiB and 256 servers, with the first open console connection recording output so two open tabs do not store each line twice; a new connection receives the stored bytes before live output, which keeps the terminal across a page reload without touching Wings. The prompt sends its command through the panel endpoint for history and audit, and the console shows the server stream only, so the response is not written twice. A VM defaults to noVNC over `/servers/{id}/vnc` and offers a corner switch to Serial, which attaches xterm to the existing `/servers/{id}/console` WebSocket. The node's Incus provider `console()` is currently an echo stub, so real VM serial output depends on the node implementing the Incus console WebSocket; the switch is still wired to the panel endpoint. The old VNC tab's keymap, password, and session history are no longer shown in Server settings; that section is removed with the other settings sections for now.

Activity Log replaces Power history. It reads the audit ledger through a new server-scoped endpoint, `GET /api/v1/servers/{id}/audit-logs`: the handler authorizes through the server read path, builds an `AuditScope::Server` that filters on `server_id`, forces the query's server filter to the path id, and hides client address and user agent for entries by other actors unless the caller is an administrator. The endpoint is an audit-ledger view, not the future Pelican operational activity feed; when that feed lands, it can replace the data source without changing the page. The frontend adds a `{ kind: "server", serverId }` scope to `AuditScope` and reuses `AuditLogView`.

Root password and hostname changes use the Incus exec path today: on a VM the guest needs the QEMU guest agent and a running instance, hostname change is refused for VMs by the Incus provider, and cloud-init is not implemented yet. The interface no longer shows hostname, root password, reinstall, resize, self-shutdown, files, terminal, installers, VM configuration, or console settings in Server settings; exposing agent availability requires a backend capability field, which is out of scope here.

Monitoring and the sidebar usage tiles read the shared `useServerMonitoring` query in `frontend/src/features/servers/monitoring.ts`. Until the backend exposes usage history, that hook returns mock series seeded from the server id and refreshes every second; replacing its query function with the real endpoint changes no component. The page stacks four gradient area charts built on the shadcn `components/ui/chart` wrapper in the ReUI `c-chart-13` style, with chart color tokens `--chart-1` through `--chart-5` added to `index.css`. The range selector is a shadcn `Select` labelled Time range, not a row of buttons or tabs. The sidebar tiles use the same snapshot as the Monitoring page's live view, so both always agree.

### 15. Access control remake

- **Admin roles:** Access Controls becomes one roles table built on `ResourceTable`. Each row shows the role name, the permanent Root Admin badge, the permission count (All permissions for Root Admin), the number of users holding the role, and the node restriction summary. The separate permission catalog section and assignments table are removed; accounts receive roles from the Users screen's edit dialog, which already owns role assignment.
- **Role sheet:** Create and edit open a `FormSheet` with the role name, `PermissionList` over the admin permission catalog grouped by resource, and `NodeRestrictionField`. The Root Admin row has no edit or delete actions because the API protects it.
- **Permission list:** `frontend/src/components/interface/permission-list.tsx` renders resource or area categories as a nested checklist: each category row has a toggle-all checkbox with an indeterminate state and a selected-count badge, and its permissions appear below in a two-column checkbox grid. Clicking the category checkbox selects or clears every permission in that category. The admin catalog filters out the `root admin` grant because the API refuses to create or grant it. Permission labels come from the action token (`node reset-password` renders as Reset Password).
- **Node restrictions:** `NodeRestrictionField` shows selected nodes as removable chips in the field and a dropdown menu to add nodes. Nodes are grouped by their `location` label, which the panel treats as the region: picking `Region · <location>` adds every node currently in that location. The saved value stays `node_ids`, so the backend's node-restriction rule is unchanged. The node list loads only while the role sheet is open and uses every page of `/api/v1/nodes`.
- **Assigned user counts:** `RoleView` gains `assigned_users`, computed from `RoleRepository::assignment_count` through `AccessService::assignment_count`. The frontend reads it through a local `RoleView & { assigned_users?: number }` row type until `just gen-api` refreshes the generated client.
- **Server access:** The server Access Control page keeps the `ResourceTable` used by non-admin server screens and shows users and organizations in one table with Account, Type, and Permissions columns. The Type column renders a `User` or `Org` badge with a matching icon. The owning user appears first as a User row with the `root` permission badge when the server is user-owned, and the owning organization appears as an Org row with the `root` permission badge when organization-owned; subusers follow as User rows with their permission counts. Subuser create and edit use `FormSheet` over the server permission catalog (`GET /api/v1/server-permissions`) grouped by area; removal uses a confirmation dialog. The inline comma-separated permission input and always-visible add row are removed. Default permissions for a new subuser remain start, stop, and restart plus websocket connect, and the backend still clamps requests to the actor's permissions. The Server Settings Ownership section becomes a to-be-constructed empty state until ownership transfer between users and organizations lands.
- **Organization ownership:** `ServerAccess` recognizes organization-owned servers: `app-access` carries the actor's organization memberships into `build_access`, and the subuser HTTP actor loads them through `OrganizationService::memberships_of_user`. Members of the owning organization hold root access to the server's subuser endpoints; ownership transfer in Server Settings stays a placeholder.
- **Organization grants:** Only the owning organization appears in Access Control; adding another organization as a grantee is not supported because the backend models server grants only as user subusers (`subusers.user_id`) plus a single server owner. Supporting organization grants requires a new grant entity, table, endpoints, and permission semantics.
- **Why:** the two screens serve different authorization models — installation-wide named admin roles versus per-server subuser grants — but both benefit from the same nested permission checklist, side-sheet editing, and explicit counts. Tabs were rejected in favor of a grouped checklist per the user's direction; page-level tabs remain forbidden.

### 16. Shared data table behavior and safe advanced search

`ResourceTable` becomes the single table shell for administration and server lists. It owns the card header, toolbar, table container, empty state, and pagination footer, so screens pass columns, a query, row actions, header actions, and optional filter fields.

- **Fit layout:** the table measures its container, assigns column widths that sum to the available width (the actions column is fixed and unpinned, the identity column receives extra weight, other columns scale from observed value length), and truncates long cells. Horizontal scrolling is disabled; users hide columns from the toolbar instead. Column resizing is not the default because pixel totals caused the sideways scroll, and pinning is off so the actions column carries no separator line.
- **Standard chrome:** the footer is always rendered in one place with the standard page sizes and alignment, including empty and loading states. An empty table renders "This table has no data." inside the table body area.
- **Actions:** `rowActions` generates the `…` column at the end of each row; `showRowActions={false}` disables it. `RowAction` and `ResourceTableAction` require an icon rendered before the label, so every header action and row menu item carries one. Toolbar controls and header actions are rendered in one shadcn `ButtonGroup` instead of a separate button outside the group, and header actions default to the neutral outline variant so only an explicit `default` variant uses the accent.
- **Toolbar:** `Search` reveals the debounced text search input; `Advanced search` opens a popover rule builder for the table's filter fields; `Columns` opens the visibility checklist. Every table derives default filter fields from its columns, and a screen can pass an explicit `filters` schema to rename keys, add options, or restrict operators. Applied rules render as removable chips and reset pagination to page 1.
- **Advanced search contract:** a rule is `{ field, op, value }` with a combinator, serialized as one URL-encoded `filter` query parameter. Each endpoint applies filters only inside the caller's existing permission and visibility scope. Endpoints with an explicit allowlist validate fields/operators and reject unknown fields with `422`; the remaining list endpoints match the serialized view fields with the shared in-memory matcher, so a filter can only narrow rows the endpoint already authorized. Values are data, never SQL or ORM fragments. The shared parser in `http-core` produces a typed filter that handlers apply to their results now and persistence adapters map to bound SeaORM expressions when push-down lands; sorting and column identifiers remain fixed maps.
- **Alternatives rejected:** client-side filtering (breaks server pagination and hides permission rules in the browser), a generic query endpoint (concentrates authorization in one dispatcher), and per-screen table shells (the source of the duplicated footers and action menus).
- **Why:** one shell removes the four competing implementations, fixes horizontal scroll, footer drift, and empty-state differences in one place, and keeps each resource endpoint responsible for its own query surface.

### 17. Firewall modes and inline rule editing

- **Modes:** The server Firewall page opens in Simple mode. Its page header actions hold a shadcn `ButtonGroup` with icon buttons for Simple (`Shield`) and Advanced (`SlidersHorizontal`) using `aria-pressed`, not tabs, plus a destructive Disable firewall button (`ShieldOff`) beside the group in both modes. Disable firewall confirms in an `AlertDialog` asking "Are you sure?" and calls `DELETE /api/v1/servers/{id}/firewall`. Simple mode uses a one-column Allowed ports `ResourceTable` with a Remove row action that commits immediately and an Add rule header action that opens a `FormSheet` with a Port field and presets for SSH, Standard HTTP, Standard HTTPS, RDP, MySQL, and PostgreSQL; the sheet stays open with the API error when saving fails. The rule model has no direction field, so opening a port means allowing that TCP port from any address to any address, which is what makes an HTTP server reachable.
- **Advanced inline table:** Advanced mode starts read-only with an Edit action. Edit switches the `ResourceTable` cells to inline editors with the `editable` prop, which skips cell truncation so inputs and selects keep their focus ring and popover anchors. Action and Protocol render shadcn `Select` cells, and Source, Destination, and Ports render `Input` cells that keep a local draft and commit on blur or Enter. Add rule appends an allow TCP rule on port 22 and row actions remove a rule; both stage changes locally, and Save sends the full rule list through `PUT /api/v1/servers/{id}/firewall/rules` before returning the table to read-only. A mutation `scope` per server serializes overlapping saves so the latest edit wins. No `FormSheet` is opened for rule edits.
- **Why:** the previous always-visible `FormRow` stacked five text fields above a read-only table and forced every rule change through a replace-all form. Inline cells behind Edit and Save keep the table as the single source of truth, make Action a real choice instead of free text, and let the administrator review staged adds and removes before persisting them.
- **Alternative rejected:** opening a side sheet per rule or saving every cell on change. A per-rule sheet adds a modal round trip for a small rule set and hides row context; saving on every change makes multi-field edits and add/remove sequences send partial rule lists.

### 18. Admin consolidation

- **Sidebar collapse:** the admin shell derived the active category as a fresh object every render and re-opened it in an effect keyed on that object, so collapsing the active category immediately reopened it. The effect is now keyed on the active category key and pathname and only opens a category when the route moves into it; the red shell test covers collapsing the active category while another category is open.
- **Activity Logs:** Logs, Activity, Operations, and Audit Logs become one Monitoring section at `/admin/activity-logs`. The screen stacks the global activity feed, operations (tasks and alerts), audit ledger, and panel log files as permission-gated `ResourceTable` sections (`log list` for activity and audit, `monitoring view` or `log list` for operations, `log list` or `log view` for panel logs) with one `PageHeader`, no page-level tabs, and the shared data grid. `/admin/logs`, `/admin/activity`, `/admin/operations`, and `/admin/audit-logs` redirect there, and the root `ADMIN_ROOT_SECTIONS` list is removed.
- **Unified Storages table:** `/admin/storage` renders one `Storages` `ResourceTable` whose rows combine storage pools, storage servers, volumes, and orphaned disks from their existing endpoints (`/api/v1/storage/pools`, `/api/v1/storage/servers`, `/api/v1/volumes`, `/api/v1/storage/orphans`), matching the server Volumes & Disks pattern: the query function fetches the endpoints the caller may read (`storage list` for pools, servers, and orphans; `volume list` for volumes) in parallel, maps each item to a row with a Type badge and normalized Location, Size, and Format fields, and pages and filters client-side with `filterItems`. Row actions follow the type: pool Delete, volume Attach/Detach, Resize, and Delete, orphaned disk Remove, storage server none. Header actions (Add pool, Add storage server, Add volume) appear only for the permitted kinds. The `MountsSection` stays below the table as its own permission-gated `ResourceTable`, the Storage route guard and nav entry accept `storage list`, `volume list`, `mount list`, and `mount view`, and `/admin/mounts` redirects to `/admin/storage`.
- **Node firewall placeholder:** `/admin/firewall` drops the firewall plans table and renders a `ResourceTable` placeholder — the card header and a blurred inert table behind the `To be constructed` empty state, the same pattern as the Server settings Notifications card — with a query that makes no API request and no controls. Node host firewall (UFW) management is specified in the active `add-node-firewall` change, which replaces this placeholder; the Firewalls nav entry stays gated by `firewall list`.
- **Extensions removed:** the frontend extension system is completely removed: `ExtensionPointsProvider`, `RenderHookProvider`, render hooks, extension admin screens, the catch-all `_app/$.tsx` route, the `/admin/extensions` route, and the admin Hooks screen and component. No screen requests `/api/v1/extensions/points`; the future Extensions capability, including lifecycle hooks and the admin screen, is specified in the new `add-extensions` change, and `add-agent-access` no longer duplicates it.
- **Admin Webhooks placeholder:** the admin Webhooks screen now renders the same to-be-constructed placeholder pattern as node firewalls and server Notifications — the card header and a blurred inert table behind the `To be constructed` empty state, with no API calls or controls. The unified global-channel rebuild is recorded in the active `add-server-notifications` change.
- **Why:** the admin sidebar should have one home per domain: one Activity Logs screen for logs and audit, mounts beside storage, and no half-removed management pages while their capabilities are deferred.
- **Alternative rejected:** keeping Logs, Activity, Operations, and Audit Logs as four sidebar entries over overlapping feeds, and keeping Mounts as a separate Infrastructure section.
- **Supersedes:** this consolidation replaces the Mounts, Operations, Activity, Logs, root Audit Logs link, and Extensions entries in the section 8 navigation table.

### 19. IP group and IPv6 subnet forms

- **Shared field set:** IP groups and IPv6 subnets both carry a name, network CIDR, gateway, netmask derived from the CIDR, at most two DNS nameservers, associated nodes, and associated node groups. `IpPool` replaces its unused `server_groups` set with `node_groups: BTreeSet<NodeGroupId>` (a `domain-networking` newtype mapped to and from `domain-platform`'s node group ids at the app boundary), and `Ipv6Subnet` gains `name`, `dns_servers`, and `node_groups`. New persisted fields use `#[serde(default)]` because parity tables store aggregate payloads, so existing rows decode without a migration.
- **Multiple-selection field:** the form uses the shared `MultiValueInput` described in section 20 for nodes and node groups, resolving chip labels from the option list and falling back to the raw id. Option queries read `/api/v1/nodes` and `/api/v1/node-groups` only when the caller holds `node list` and `clustering list`; the backend still authorizes both endpoints. The screen resolves ids to names in its tables and falls back to the raw id when a name is not readable.
- **Addresses table inside the IP group sheet:** the Add IP group sheet stages addresses locally: Add range expands the inclusive IPv4 range (ordered, within the 5000-address cap, skipping duplicates) and Add IP appends one address into a shadcn `Table` inside the sheet; Remove drops a staged row; Create sends the remaining list in `CreateIpPool.addresses` and the service adds them in the same transaction. The Edit IP group sheet loads the group's live addresses with `listPoolAddresses`, shows state and holder, adds through the existing single and range endpoints, and removes free addresses through `DELETE /api/v1/ip-pools/{id}/addresses/{address_id}` (assigned addresses return 409 through `PoolIp::ensure_removable`); Save sends `PUT /api/v1/ip-pools/{id}` with name, nameservers, nodes, and node groups while CIDR and gateway stay fixed so addresses remain in-subnet. The IPv6 sheet carries the same fields and shows the subnet's allocated addresses read-only; `PUT /api/v1/ipv6-subnets/{id}` updates name, nameservers, nodes, and node groups.
- **Node-group-aware placement:** `NetworkingService` receives the node group repository; `pools_on(node)` and IPv6 subnet selection return pools/subnets whose direct node set contains the node or whose node groups contain a group that holds the node, so a node group association serves its member nodes without duplicating each node id.
- **Why:** typed comma-separated node ids hid the node list, server groups had no consumer on IP pools, IPv6 lagged behind IPv4 with no nameservers or scope, and addresses could only be managed in a separate table below the screen. Selecting names from the real node and node-group lists and managing addresses inside the group sheet keeps every group setting in one place while the backend keeps validation and permission checks.
- **Alternative rejected:** creating the pool first and adding addresses afterwards from the screen's separate Pool addresses table (forces an extra round trip and splits one group edit across two surfaces), and storing node groups in the old `server_groups` field (leaves a misleading API contract).

### 20. Unified multi-value input

- **One control everywhere:** `MultiValueInput` in `frontend/src/components/interface/multi-value-input.tsx` replaces both the comma-separated text inputs and the two multiple-selection dropdowns. It renders selected values as removable chips in the same bordered field as a text input, commits on Enter or blur, splits comma- and newline-separated pasted text, removes the last chip on Backspace, and accepts typed custom values when the field is free-form. Option-backed fields pass `options` and set `allowCustom={false}` so the field filters suggestions, hides selected options, and maps labels to ids. The component is self-contained rather than using the Base UI combobox wrapper because Base UI filters fixed items only and does not support free-form token entry.
- **Migration:** every existing multi-value surface uses the shared control: backup and database host nodes, egg images, startup commands, features, tags, and rules, SSO scopes, webhook events, API key permissions, server tags, file compress sources, network IP group and IPv6 node and node-group scope, and role node restrictions. Form state stores `string[]` instead of a comma-joined string, so the split helpers disappear and API payloads receive arrays directly. The role node restriction passes node options plus synthetic region options whose `values` expand to every node in that location, keeping the saved `node_ids` contract. Fields whose nodes are not already loaded read `/api/v1/nodes` only while their sheet is open and the caller holds `node list`; the backend still authorizes every request. Labels drop the `(comma-separated)` suffix.
- **Why:** the panel had plain text inputs that required users to remember comma syntax, a Base UI chip combobox for network scope, and a dropdown checkbox menu with separate chips for role restrictions. One component gives every multi-value field the same appearance, keyboard behavior, and removal affordance.
- **Alternative rejected:** keeping the Base UI combobox for option-backed fields and plain text inputs for free-form fields (two looks for the same concept), and keeping `MultiCombobox` as a second wrapper around the new component (duplicate API with no consumer).
- **Supersedes:** the earlier `MultiCombobox` wrapper and Base UI `combobox` usage from task 33; the network forms now pass their node and node-group options to `MultiValueInput`.
### 21. Settings cleanup, SSO split, mail, webhooks, and extension removal

- **Active settings link:** section links in `AdminShell` use exact path matching (`activeOptions={{ exact: true }}`), so opening `/admin/settings/containers` no longer leaves Panel Settings selected while its own section is active.
- **SSO split:** Authentication providers leave Panel Settings. Panel-wide social OAuth and OIDC providers plus LDAP directory authentication move to Settings > Authentication (`settings-authentication.tsx`), which filters out organization-scoped providers. Organization-scoped SSO providers stay in organization settings, and the admin Organizations inspect sheet embeds the same `OrganizationSsoProviders` component filtered to the selected organization and gated by SSO permissions; their copy states that members sign in by email. The sign-in view keeps the standard email-or-username and password form as its default path and exposes organization SSO only through a dedicated "Sign in with SSO" action, which asks for the email, posts it to `/api/v1/sso/discovery`, redirects to the returned authorize URL when organization SSO exists, and otherwise reports that no SSO applies.
- **Mail page:** `settings-mail.tsx` renders the Mail page with an SMTP configuration `ResourceTable` placeholder (blurred inert rows, no API calls), mail notification toggles that save only `mail_notifications` through `PUT /api/v1/settings`, and the email templates table. The full future mail transport, sender, template, delivery, and lock behavior is proposed in `add-mail-settings`.
- **Panel Settings removals:** Hostname, Panel information, TLS certificate, Database tools, License, Cloud setup, Support access, Hooks, Authentication providers, and email are removed from the screen and their dead panel/support/hook components are deleted. Panel Settings now keeps branding, appearance, display and navigation, and language under one Save button, plus notices; LDAP moved to Authentication, activity and maintenance moved to Limits & Security, and update controls are removed.
- **Extensions removed from the interface:** all frontend extension points, render hooks, extension admin screens, catch-all route, `/admin/extensions` route, and extension hook settings are deleted; no extension request is made. The backend extension API remains until `add-extensions` lands.
- **Admin Webhooks placeholder:** `/admin/webhooks` now shows the card header and blurred inert table behind the `To be constructed` empty state with no webhook API calls, matching the Firewall and server Notifications placeholders; `add-server-notifications` records the future unified screen.
- **Why:** the user asked for organization SSO to work from the login screen, social logins and mail to have their own Settings pages instead of crowding Panel Settings, dead panel operations and extension chrome to disappear, and admin webhooks to be honest about its unfinished state.
- **Alternative rejected:** leaving authentication providers inside Panel Settings and adding social logins below them, which keeps organization SSO indistinguishable from installation-wide social providers and keeps the removed panel operations reachable.

### 22. Explicit SSO action and remembered sessions

- **SSO action:** The sign-in view keeps the standard email-or-username and password form as the default. A dedicated "Sign in with SSO" button opens an email-only discovery step that calls `/api/v1/sso/discovery`; a matching organization SSO provider redirects to its authorize URL, and no match reports that no SSO applies instead of silently switching to password entry. The standard form never calls discovery.
- **Remembered sessions:** The sign-in view has no remember-me checkbox. Interactive logins from the password form, two-factor verification, and SSO callbacks always create remembered sessions, and the session cookie carries `Max-Age` equal to the configured remembered-session lifetime so closing and reopening the browser keeps the user signed in.
- **Why:** the user wanted the normal Better Auth UI sign-in behavior restored, organization SSO still reachable from an explicit action, and sessions to survive a browser restart without a remember-me choice.
- **Alternative rejected:** keeping email-first discovery on every sign-in submit, which made the password path depend on an extra network call and hid the standard form, and leaving the cookie as a browser-session cookie, which discarded remembered credentials on browser close.

## Risks / Trade-offs

- [Re-adding shadcn components overwrites `components/ui` restyles] → Keep the styling in tokens where possible, note in `docs/agents/interface.md` that `components/ui` is customized, and install the ReUI chart components from `add-node-monitoring` after this base lands, re-checking the token mapping.
- [Branding colors can break the neutral calm] → Accent applies only to primary actions and selection; verify contrast with light/dark and a saturated brand color.
- [Removing tinted stat cards reduces at-a-glance scanning] → Keep semantic color on the value and a small status icon; revisit if the user wants stronger emphasis.
- [ReUI data grid carries its own shadows and radii] → Map its CSS variables to the tokens; do not fork its source.
- [Lint guard flags a legitimate utility] → The per-line escape comment requires a reason; keep the forbidden list narrow (only the decorative utilities the language bans) and never widen it to catch-all classes.
- [Placeholders conflict with no-control-without-a-backend] → Placeholders are declared in the spec, render only an inert empty state, call no API, and are gated by `root admin` or the existing feature permission.
- [Merged settings pages become long] → Stacked sections with clear section titles; no page-level tabs per the interface spec.
- [Route moves break bookmarks] → Redirect stubs for every moved route.
- [Range add can create thousands of rows] → Enforce the 5000-address cap, validate bounds, and make range add idempotent by filling only missing addresses.
- [Media group artwork override needs a schema/API change] → Add the optional field with a migration and regenerate the client; fall back to distribution artwork and then the generic image.
- [Merged Activity Logs becomes a long page] → Keep permission-gated stacked sections with clear ResourceTable titles; no tabs per the interface spec.
- [Removing frontend Extensions leaves backend extension endpoints without a UI] → The extension API remains in place, no screen requests it, and the `add-extensions` change owns the rebuilt Extensions system and admin screen.
- [Client-merged Storages table pages in memory] → Admin storage resources are few per panel and each source endpoint stays permission-scoped; a unified backend endpoint can replace the client merge if volume counts grow.
- [Removed network features leave backend endpoints without a UI] → DNS, VPC, security-group, and firewall-plan routes remain in the backend, and the future `add-domain-name-server-records` and `add-node-firewall` changes own their replacements or retirement.
- [Backend payload compatibility for new pool fields] → New `IpPool` and `Ipv6Subnet` fields carry `#[serde(default)]`, so old JSON payloads decode with empty node groups, nameservers, and names.
- [IPv4 range expansion happens in the browser before create] → The sheet caps staged ranges at 5000 addresses and the service revalidates subnet containment, duplicates, and the cap; the edit sheet uses the server range endpoint directly.


### 39. Settings split and administration search

- **Panel Settings:** keeps branding, appearance, display units and width, navigation layout, default language, and notices under one Save button. The resource search card, API credentials, login throttling, backup throttling, captcha, rate limits, allocation or client settings, webhook retention, LDAP, activity retention, maintenance, update controls, and dashboard update entry are not on the screen.
- **Container Settings:** `/admin/settings/containers` stops being a placeholder and owns the runtime settings that are not panel-wide display or security policy: client allocations, allocation creation and port range, client databases, editable server descriptions, and the file edit limit shown in megabytes. It saves through `PUT /api/v1/settings` with a partial payload and does not expose random database host selection.
- **Limits & Security:** `/admin/settings/limits` groups Container limits, Login security, Activity, Maintenance, and Notifications as separate cards: rate limits, backup throttling, and transfer batch timeout in Container limits; captcha and login throttling in Login security; activity retention and administrator activity visibility in Activity; the maintenance toggle in Maintenance. A Notifications card is an inert to-be-constructed placeholder owned by `add-server-notifications`, with no webhook timeout or retention controls. Saving sends the container limits, login security, and activity panel settings fields through `PUT /api/v1/settings` and the attempt and ban values through `PUT /api/v1/security/throttle` together; maintenance calls `PUT /api/v1/panel/maintenance` immediately, and no update controls or update requests remain.
- **API Credentials:** `/admin/settings/api-credentials` shows an inert to-be-constructed placeholder over a blurred credentials table instead of a credentials table or an API endpoints table; developer API endpoint documentation lives in GitHub, and the future system is planned in `add-api-access` alongside agent access. Account Security settings and organization settings render inert API keys cards until `add-api-access`.
- **Administration search:** `AdminShell` renders one search field with a search icon between Back to dashboard and the category navigation. It debounces input, queries `GET /api/v1/search` only for non-empty terms, labels each hit by kind, and routes hits to the server detail, node detail, users, operating systems, or network screen. The backend search adds IP pool name hits with kind `ip-pool` alongside the existing address hits.
- **Why:** the user asked for settings to stop being a catch-all, for API keys to become placeholders until the future API system, for throttling and timeouts to be grouped by category with notifications deferred, and for a working administration-wide search instead of a search table buried in Panel Settings.
- **Alternative rejected:** keeping the search table inside Panel Settings or adding a second search endpoint for the shell. Reusing `GET /api/v1/search` keeps visibility and authorization rules in one place.

### 40. Settings cleanup follow-up

- **File edit limit:** the Container Settings input and description use megabytes; the form converts to `file_edit_limit_bytes` on save.
- **Random database host:** removed from Container Settings; database host association is configured on the Databases screen.
- **Databases:** the admin Databases sheet opens from Add database and uses the shared `NodeRestrictionField` multi-select combobox, which offers node locations (regions) and individual nodes; picking a region adds every node in that location. The host API stores node ids, so a region association is the set of nodes in that location.
- **Virtualization Settings:** VPS plans and User plans are removed because they belong to Billing, and VirtAI is removed because the panel will not use it; the screen keeps recipes and clustering. Backend plan and VirtAI routes remain unchanged because regenerating the OpenAPI document and frontend client requires the backend container toolchain, which is unavailable in this environment.
- **Notifications:** the Notifications card on Limits & Security is a to-be-constructed placeholder; the existing `add-server-notifications` change owns the unified notification system and its runtime timeout and retention settings.
- **API keys:** every UI surface that displayed API keys or credentials becomes an inert to-be-constructed placeholder; the future API system is planned in `add-api-access` alongside `add-agent-access`, with developer API documentation in GitHub instead of an in-app endpoints table.

### 41. Final settings consolidation

- **One Panel Settings save:** `settings.tsx` loads branding and panel settings together, holds one combined draft for branding, appearance, and display/navigation fields, and saves `PATCH /api/v1/settings/branding` and `PUT /api/v1/settings` together under one Save panel settings button. `settings-display.tsx` exports the controlled display fields instead of its own form and save.
- **Authentication:** Social Logins is rebranded to Authentication at `/admin/settings/authentication`; the old `/admin/settings/social-logins` route redirects there. The page keeps the panel-wide social OAuth/OIDC providers table and adds the LDAP directory card, which was removed from Panel Settings and is gated by SSO view permission. The LDAP card uses the same `SettingsGroup` and `SettingsRow` rows as Panel Settings, with one Save LDAP button below the rows.
- **Limits & Security:** Activity retention and Hide administrator activity moved from Panel Settings into an Activity card; the Maintenance toggle lives in a Maintenance card and uses only `GET /api/v1/panel/operations` and `PUT /api/v1/panel/maintenance`. All update controls, update status rendering, dashboard update entry, and update API requests are removed from the interface; the backend update endpoints remain unchanged for the future updater work.
- **Why:** the user asked for Operations to belong to Limits & Security, LDAP to live under a rebranded Social Logins page, update controls to disappear leaving only a Maintenance toggle, and the remaining Panel Settings fields to share one Save button.
- **Alternative rejected:** keeping separate branding and display save buttons or leaving update controls under a hidden permission. One save matches the user's request; removing update controls from the UI keeps the maintenance path simple.

## Open Questions

- Exact radius (`0.25rem` vs `0.375rem`) and density are tuning knobs; the user will fine-tune during implementation without changing specs or tasks.
- The Access category is rebranded to **Directory** in this plan; alternatives are Identity, Tenancy, or Accounts. Renaming later is a label/key change in `ADMIN_CATEGORIES` and the navigation tests.
- Monitoring metric storage, collection boundary, and retention are decided in `add-node-monitoring`.

## Parity merge (origin/main PR #19)

`origin/main` at `0abc22a` merged `feat/add-pelican-parity` (archived as `2026-12-18-add-pelican-parity`, plus `2026-12-18-fix-pelican-parity-wiring`). The merge base is `a63b37f`. The branch has not yet applied tasks 1–6 (tokens, primitives, opaque shells, base components, copy sweep, design contract and style guard); its delivered work is the admin IA (7–13), `ResourceTable`/`FormSheet` (14, 21, 26, 27), server routes/sidebar (16–17), access control (18), container settings cleanup (19), server pages/settings (20), power controls (22), and firewall modes (23–25). The merge must port origin/main behavior into that stack, not restore the old one.

### Backend and API changes

- **Paged envelopes:** list endpoints that previously returned bare arrays now return `{ data, meta }` (`Page<T>`). This affects server power actions, addresses, volumes, disks, backups, IP log, bandwidth, samples, alerts, files, containers, installers, applications, IP pool addresses, API credentials, notices, email templates, hooks, imports, passthrough, node groups, server groups, SSO sign-in providers, identities, and passkeys. HEAD call sites and test mocks must unwrap `data.data` or use `fetchPage`.
- **Query contracts:** origin/main adds per-endpoint query structs with field-specific filters plus `sort`, `direction`, `page`, and `per_page` (cap 100). HEAD's `SearchPageQuery` sends `search` and a URL-encoded JSON `filter` (cap 200) and is ignored by the new query structs. Affected HEAD screens: roles, nodes, backups, admin servers, hooks, and every screen on a rewritten endpoint. `docs/agents/rest-api.md` and `http-api` spec also disagree on the cap.
- **Semantic conflicts:** clone is administrator-only on HEAD (from `add-user-server-clone-migration`) but owner/full-access on origin/main; suspension is owner-or-admin on HEAD but requires `ServerUpdate` on origin/main's HTTP handler; Activity Log reads the audit ledger (`GET /servers/{id}/audit-logs`) on HEAD while origin/main adds the operational activity feed (`GET /servers/{id}/activity`); SFTP credentials are readable through HEAD's new `GET /servers/{id}/sftp/credentials` while origin/main is POST-only "shown once"; organization ownership semantics differ between HEAD's `ServerAccess` and origin/main's `AppState::server_access`; HEAD adds role `assigned_users`, IP group nameservers/scope/range endpoint, and media group artwork that origin/main lacks.
- **Generated files:** `backend/openapi.json` and `frontend/src/client/*` conflict and must be regenerated with `just gen-api` after the backend settles. `frontend/src/routeTree.gen.ts` regenerates after the route files settle.

### Administration UI changes

origin/main adds screens and capabilities on the pre-minimal-interface stack (`DataTable`, `DataGridCard`, `UserRowActions`, inline `FormRow` stacks, `Dialog` forms, filled `Badge` pills, `rounded-xl` surfaces, and `useTranslation` everywhere):

| Capability | origin/main route | Gate | Placement in this change |
|---|---|---|---|
| Global activity feed | `/admin/activity` | `log list` | Monitoring category |
| Database hosts | `/admin/databases` | `database list`/`view` | Infrastructure category |
| Eggs | `/admin/eggs` | `egg list`/`view` | Servers category, replacing the Docker Images placeholder |
| Extensions | `/admin/extensions` | `settings view`/`list` | Settings category |
| Panel health | `/admin/health` | `health view` | Monitoring category |
| Panel logs | `/admin/logs` | `log list`/`view` | Monitoring category |
| Mounts | `/admin/mounts` | `mount list`/`view` | Infrastructure category |
| Webhooks | `/admin/webhooks` | `log list` | Monitoring category |
| Node detail | `/admin/nodes/$nodeId` | `node view` | Drill-down from Infrastructure > Nodes |
| Extension admin screens | catch-all `/_app/$` | screen permission | Admin sidebar links from extension points |

Existing admin screens were rewritten on the old stack and must keep the HEAD `ResourceTable`/`FormSheet` versions, porting only new behavior: notices audience/user selection and editing, panel update status and database restore confirmation (`confirm: true`), backup destinations credentials and the hosts/settings/orphaned sections, node name link to detail, and panel runtime settings. Route conflicts keep HEAD's layouts and redirects (`/admin/access`, `/admin/dns`, `/admin/panel`, `/admin/platform`, `/admin/clustering`, `/admin/media/*`, `/admin/servers`); origin/main's tests and e2e specs must move to the new paths. `routes/_app/admin/nodes.tsx` must become a layout or be replaced by `nodes/index.tsx` so `/admin/nodes/$nodeId` renders.

### Server UI changes

origin/main adds server-detail tabs and providers: `ServerAccessProvider` and `useServerAccessQuery` (`GET /servers/{id}/access`), console command submission/history and console preferences, Files, Schedules, Databases, Mounts, Allocations, Startup, Notifications, Transfers, Webhooks, Configuration, Tools, Console settings, and admin Limits/Install logs. HEAD replaced tabs with the server-scoped sidebar and routed pages; origin/main's `detail/tabs.ts` and `Tabs` screen are discarded. The merge keeps HEAD's `$serverId.tsx` layout and child routes, adds child routes for retained capabilities, and extends `ServerShell` pages. HEAD's `storage-page`, `backups-page`, `firewall`, `access-control`, `settings-page`, `sftp-card`, `rescue`, `console-page`, `monitoring-page`, and `sidebar-usage` remain authoritative; origin/main's `infrastructure.tsx`, `lifecycle.tsx`, `subusers.tsx`, `tools.tsx`, and `stats-chart.tsx` are modify/delete conflicts whose unique behavior must be salvaged into the routed pages or explicitly deferred. `Console` merges HEAD's VNC/Serial switch with origin/main's command history, preferences, and error banner. `ServersList` ports hostname/organization creation fields from origin/main.

### Shared frontend systems

- **Localization:** origin/main adds `lib/i18n` (`LanguageProvider`, `useTranslation`, `en-US` and `pt-BR` catalogs) and converts all auth, admin, shell, dialog, spinner, installer, and server components. HEAD's new screens are hardcoded English and have no catalog keys. The `pt-BR` catalog conflicts with the repository's English-only rule.
- **Extensions and render hooks:** `lib/extensions` loads `/extensions/points`, registers language packs, exposes `adminScreens`, and `lib/render-hooks` renders eight positions (`footer-start`, `footer-end`, `header-actions`, `header-widgets`, `page-components`, `server-tabs`, `console-widgets`, `form-steps`). These providers, the catch-all route, shell links, and hook placements must merge into HEAD's `_app.tsx`, `AppShell`, `AdminShell`, `ServerShell`, `AuthLayout`, and console page. `server-tabs` has no tab bar after this change.
- **Installer:** new unauthenticated `/installer` wizard on old kit fields, raw checkboxes, and filled badges; restyle with HEAD primitives.
- **Branding and appearance:** `display_width`, `navigation_layout` (top navigation), `default_language`, `useOptionalBranding`, console row/font preferences in account customization, and larger test timeouts.
- **Shells and account menu:** keep HEAD's collapsible Servers navigation, Back to dashboard placement, account menu order, separators, and Leave Admin Dashboard behavior; add i18n labels, extension links, render hooks, and display-width handling. Apply the opaque flat shell rule (remove `backdrop-blur` and the Admin pill).

### Test and doc impact

HEAD tests that mock list endpoints as arrays must move to `Page` envelopes (placement, addresses, power actions, backups, volumes, disks, alerts, notices, credentials, email templates, hooks, SSO providers, passkeys). origin/main tests that render old routes, tabs, categories, inline forms, or `DataTable` interaction must move to the merged routes, `ResourceTable`/`FormSheet` actions, and HEAD copy. E2E `flow.spec.ts` and `parity.spec.ts` must follow the merged navigation and sheet flow. `docs/agents/frontend.md` conflicts on shell/route lines; `docs/agents/interface.md` and `rest-api.md` stay HEAD-owned with origin/main behavior added.

### Approved merge decisions

- **D1 Localization:** keep the interface in English; i18n is a future PR. Adapt origin/main's translated components to English literals, do not adopt `LanguageProvider`/catalogs/language packs in this merge, and leave the localization work for a separate change.
- **D2 Query contract:** extend origin/main's per-endpoint query structs with HEAD's `search` and shared structured `filter` parser so Advanced Search works everywhere; keep the `per_page` cap at 200 and align main's `http-api` spec.
- **D3 Server pages:** add core parity routes now — Files, Schedules, Databases, Mounts, Allocations, Startup, Notifications, plus admin-only Transfers and Webhooks; keep Server settings as its three cards; defer Lifecycle/Tools/Configuration/Console settings and drop the dead Containers tab. Adopt `ServerAccessProvider` for per-server page and control gating.
- **D4 Admin navigation:** place new screens in existing categories — Monitoring gets Activity, Health, Logs, Webhooks; Infrastructure gets Databases, Mounts, and the Nodes drill-down; Servers gets Eggs replacing the Docker Images placeholder; Settings gets Extensions. Keep Containers and Container Settings placeholders.
- **D5 Access rules:** keep HEAD's administrator-only clone and owner-or-admin suspend; update origin/main's tests and spec.
- **D6 Activity source:** switch the server Activity Log to origin/main's operational activity feed (`GET /servers/{id}/activity`); keep the audit endpoint for audit APIs and admin Audit Logs.
- **D7 Visual base timing:** implement tasks 1–6 now (tokens, primitives, opaque shells, base components, design contract, style guard) before/while adapting the merged UI.
- **D8 Extensions and render hooks:** keep extension admin screens as permission-filtered sidebar links; render the `server-tabs` hook in the server layout for plugin compatibility and document that server pages are routes.

### 22. Shared frontend building blocks and guard

This is a pure refactor: no screen behavior, route, permission, or copy changes. The repeated UI patterns found across the frontend become shared building blocks so future screens compose them instead of copying markup.

- **Shared modules:** `ConfirmDialog` owns the destructive confirmation dialog; `tableColumns` / `tableColumn` in `features/admin/columns.tsx` own the data-grid header and column defaults; `clientPage` in `features/admin/query.ts` owns in-memory paging; `Field` in `features/admin/kit.tsx` owns one label plus one control (text input by default, or a select, textarea, or other control as its child); `ErrorAlert`, `ErrorText`, `LoadingText`, and `SettingsCard` join the interface primitives; `PasswordInput` owns the show/hide password field; `StatusBadge` and the status tone helpers live in `components/ui/badge.tsx`; `useQueryData` wraps fetcher failures through `toApiError`; `useDraftSheet` owns create/edit sheet open state and draft reset. `ErrorAlert` and `errorMessage` move to `components/interface/primitives.tsx` and `lib/api.ts` so primitives and screens share one error presentation without a feature-to-component dependency.
- **Migrations:** every repeated `AlertDialog` confirmation uses `ConfirmDialog` except the two-factor dialogs that need a code field or media icon; every data-grid column definition uses the column factory (custom-header columns stay raw beside it); every local page slicer uses `clientPage`; every labeled field uses `Field`; every alert/loading line uses the feedback primitives; `Section` is removed in favor of `SettingsGroup` with `error` and `surfaceClassName`; every query `try/catch` uses `useQueryData`; the account, organization, and security cards use `SettingsCard`; and status badges use `StatusBadge`.
- **Guard:** `leaf/shared-components` in `frontend/scripts/oxlint-plugin-leaf.ts` runs in `bun run lint` alongside the interface style rule. It rejects raw `<AlertDialog`, `<DataGridColumnHeader`, local page slicers, raw password toggles, raw error/loading paragraphs, raw field wrappers, raw settings card headings, computed-variant `<Badge`, and `queryFn` `try/catch` copies, with a per-line `// shared-components: allowed — <reason>` escape for legitimate exceptions. The rules are documented in `docs/agents/interface-design.md` and `docs/agents/frontend.md`.
- **Duplication guard:** `leaf/component-duplication` in `frontend/scripts/oxlint-plugin-leaf.ts` visits every application `.tsx` file through the Oxlint AST, builds a structural signature for each JSX block of four or more elements, and reports blocks repeated in two or more places. Tag names, attribute names, normalized `className` tokens, and child structure stay in the signature; text and expression children become placeholders, so copies with different data match. Roots that are shared primitives (`Field`, `FormSheet`, `SettingsRow`, `Select`, `DialogFooter`, `CardHeader`, and the other layout/form primitives) are ignored as ordinary composition, nested repeats are suppressed in favor of the outermost block, and a per-line `// component-duplication: allowed — <reason>` escape covers legitimate exceptions. Rule tests in `frontend/scripts/oxlint-plugin-leaf.test.ts` cover detection, the ignored roots, nested suppression, attribute normalization, and the escape.
- **Extracted components:** the guard found repeated blocks in the installer (`HostPortFields`), mounts (`AssociationSection`), the user edit dialog (`SwitchSettingRow`), panel logs (`LogPanelHeader`), and the invitation list and row (`InvitationSummary`); those components replace the copies, and the redundant SelectInput wrappers in VirtAI are gone.
- **Why:** the duplicated blocks had drifted and hid shared fixes (pending state, destructive variant, paging order, header defaults, error formatting) in dozens of copies. One module plus a lint guard keeps new screens on the same contract.
- **Alternative rejected:** leaving the patterns to convention alone. The existing style guard exists because prose rules drift; the same reasoning applies to the component patterns.

### 42. Monitoring range Select and unified Backups

- **Monitoring range:** the Monitoring page renders Monthly Average, Weekly Average, Hourly Average, Minute Average, and Second live view in a shadcn `Select` labelled Time range instead of a row of `aria-pressed` buttons; the selected range still drives the shared mock series.
- **Backups navigation:** Backups moves from Infrastructure to the Servers category because it owns server backups and backend DB backups. Backup settings moves to its own page at `/admin/settings/backups` under Settings, gated by `backup list` with controls disabled without `backup update`.
- **Unified Server backups table:** `/admin/backups` stacks Server backups above Backend DB backups. Server backups merges backup hosts, backup destinations, master backup history, and orphaned backups into one client-paged `ResourceTable` with a Type column (`Host`, `Destination`, `Backup`, `Orphaned backup`) and per-type row actions (Delete host; Test and Delete destination; Create server from an orphaned backup). Orphaned backups are removed from the history rows by backup id so each appears once. The Backend DB backups table lists panel database backups with Record backup.
- **Backup plans removed from the interface:** the Backup plans table, Add plan sheet, and `/api/v1/backups/plans` requests are removed from the admin screen; the backend plan endpoints and scheduled-backup service remain unchanged because the backend container toolchain is unavailable to regenerate the OpenAPI client and scheduled backups depend on plans.
- **Why:** the user asked for the monitoring ranges to use the shadcn Select, for backup plans to leave the admin screen, for server backups and backend DB backups to be distinguished, for Backups to sit under Servers, for backup settings to have their own Settings page, and for destinations, history, orphaned backups, and backup hosts to share one table.

### 43. Server creation dialogs by list kind

The containers list holds Wings game servers (kind `game`) and its creation dialog follows Pelican's create-server form: Name, External ID, Node, Owner, Egg, Startup command, Docker image, Cores, Memory MB, Disk GB, Swap, CPU threads, OOM killer, and the allocation, database, and backup limits. The Startup command and Docker image selects list the selected egg's commands and images with the first option selected, and the request carries `kind: "game"`, `egg_id`, `startup`, and `image`; Template, ISO, Hostname, Plan, and IPv6 are omitted. The virtual machines list keeps Name, Hostname, Node, Owner, Template, ISO, Plan, IPv6, and the resource fields, and its Template select lists VM templates only.

Templates carry a virtualization kind (`vm` or `container`) stored in the template payload, defaulting to `vm` for rows written before the field existed. The admin Add template sheet asks for the kind, the template view exposes it, `GET /api/v1/templates?kind=` filters by it, and the VM dialog lists only VM templates. The server create handler rejects a template whose kind does not match the server kind with 422, so the rule holds outside the interface too.

### 44. Pelican egg catalog and repository discovery

The egg catalog defaults to Pelican's index (`content/pelican.json` from the `pelican-eggs.github.io` repository); `LEAF_EGG_CATALOG_URL` overrides it. The index parser accepts the Pelican `nests` shape beside the Leaf `entries`/array shapes: each nest egg becomes an entry whose identifier is the slug of the egg name (with a numeric suffix when a name repeats), whose version is `meta.version`, whose URL is `download_url`, and whose tags carry the nest name.

Egg documents are JSON or YAML. Pelican YAML exports normalize to the portable document: empty maps for list fields become empty arrays, numeric, boolean, or null variable defaults become strings, an empty-map or null `rules` value becomes an empty list, a base64 `image` icon is dropped, and `sort` maps to `sort_order`. The JSON value model preserves document order (`serde_json/preserve_order`), so a Pelican `docker_images` map keeps its declared order and the first image remains the default. Minecraft eggs read the EULA from `eula.txt`, not the environment: when an egg declares the `eula` feature, provisioning appends `mkdir -p /mnt/server` and `printf 'eula=true\n' > /mnt/server/eula.txt` to the install script so the server's first start passes the EULA check.

The catalog repository accepts a Pelican or Leaf index URL, a GitHub organization URL (`https://github.com/<owner>`), or a GitHub repository URL (`https://github.com/<owner>/<repo>[/tree/<branch>[/<path>]]`). A GitHub repository is crawled: the default branch is resolved through the GitHub API when the URL omits it, the recursive git tree lists the blobs, JSON and YAML candidates outside `.github/` under the optional subdirectory are fetched as raw documents with bounded concurrency, and the catalog service validates each document as an egg (normalize plus the egg domain constructor). A GitHub organization is crawled the same way across every active repository returned by the user repositories endpoint (archived repositories and dot repositories such as `.github` are skipped, and a repository whose tree is absent is skipped). Only valid egg documents are indexed, each pointing at its raw URL; invalid documents are skipped and a source with no valid eggs is rejected with 422, leaving the cached catalog and remembered URL unchanged. When the same egg appears as both a Pelican document (`PLCN_*`) and a Pterodactyl document (`PTDL_*`), discovery keeps the Pelican entry and drops the Pterodactyl duplicate; Pterodactyl-only eggs stay indexed and same-format name repeats get a numeric suffix. `LEAF_GITHUB_TOKEN`, when set, authenticates the GitHub API requests; GitHub blob page URLs used as document URLs convert to their raw form before fetching.

### 45. Design drift enforcement

The branch audit found three places where later commits drifted from the design established in this change: slide/zoom/scale animations violated the restrained-motion scenario, single-endpoint lists fetched every page and sliced in the browser despite the server-driven data-grid requirement, and several screens kept custom table empty copy after the shared table behavior was adopted.

- **Motion:** the slide, zoom, scale, and drawer-easing classes from the animation commits are removed; overlays and menus fade only, the custom motion tokens are deleted, and `leaf/interface-style` rejects `zoom-*`, `slide-*`, `transition-transform`, `active:scale-*`, and `ease-drawer`.
- **Server paging:** `leaf/server-paging` rejects `fetchAllPages(` and `clientPage(` calls outside `features/admin/query.ts` unless the line or first three lines carry `// server-paging: allowed — <reason>`. Single-endpoint lists use `fetchPage`; the remaining exceptions are merged multi-endpoint views (unified Storages, unified Backups, server Volumes & Disks, server Access Control, server Schedules) and inline arrays from one document (tasks, firewall rules, startup variables, directory entries, health checks).
- **Server-side filters:** the admin servers structured filter accepts `node_id`, the node detail servers table sends it instead of filtering every page locally, and the SSO provider list accepts `panel` and `organization_id` so the Authentication screen and organization SSO panels page on the server.
- **Shared empty copy:** `ResourceTable` no longer accepts a per-screen `empty` prop and always renders "This table has no data."; screen copy was tightened to remove repeated table descriptions and filler.
- **Tough rules:** `leaf/shared-components` rejects `@/components/ui/tabs` imports and `<Tabs` outside the primitive module; `AGENTS.md` requires archiving a completed change in the same pull request, forbids appending unrelated work to an active change, requires design decisions to land in design/spec/docs/guards in the same change, and keeps blocked verification tasks unchecked and reported; `just verify` runs `openspec validate --all --strict` through `just spec-check`.
