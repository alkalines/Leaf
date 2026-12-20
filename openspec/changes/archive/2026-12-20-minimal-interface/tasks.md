# Tasks

## 1. Tokens

- [x] 1.1 Redefine the neutral palette, flat surface aliases (`--card`, `--sidebar`), single radius scale, and border values in `frontend/src/index.css`; verify `bun run build` succeeds and branding overrides still apply.
- [x] 1.2 Confirm semantic tokens are used only for status and key values by scanning `frontend/src` for tinted backgrounds and filled status chips; record the list of call sites to update.

## 2. Shared primitives

- [x] 2.1 Restyle `PageHeader`, `Surface`, `SettingsGroup`, `SettingsRow`, and `EmptyState` in `frontend/src/components/interface/primitives.tsx` to the flat neutral style; verify existing primitive consumers render and `bun run test` passes.
- [x] 2.2 Restyle `StatCard` so the card stays neutral and tone applies to the value and status detail; update any test asserting the old tinted card and verify the dashboard test passes.

## 3. Shells

- [x] 3.1 Make the `AppShell` and `AdminShell` headers and sidebars opaque and flat, remove the admin badge pill, and keep sticky behavior and borders; verify `frontend/src/features/interface/shell.test.tsx` passes.
- [x] 3.2 Check the normal and admin shells at desktop and narrow widths in light and dark; verify no translucent or blurred chrome remains.

## 4. Base components

- [x] 4.1 Align `button`, `badge`, `card`, `input`, `textarea`, and `label` with the token radius, border, and status-label style; verify `bun run lint` and `bun run test` pass.
- [x] 4.2 Align `dialog`, `alert-dialog`, `dropdown-menu`, `select`, `popover`, and `tabs` to flat bordered surfaces with opacity-only motion; verify overlay tests and manual open/close in a browser pass.
- [x] 4.3 Map the ReUI data grid surface and border variables to the neutral tokens without editing its internals; verify admin list screens render with flat surfaces.

## 5. Screen sweep and copy

- [x] 5.1 Apply the primitives and remove one-off decorative styles across dashboard, servers, settings, organization, auth, and admin screens; verify each screen's existing component tests pass.
- [x] 5.2 Tighten titles, descriptions, and empty-state copy on the swept screens per the concise copy requirement; verify no filler or duplicated labels remain.
- [x] 5.3 Update `docs/agents/interface.md` to point at the design contract, note that `components/ui` is customized, map ReUI variables to the neutral tokens, and document the new administration categories and placeholder policy.

## 6. Design contract and enforcement

- [x] 6.1 Write `docs/agents/interface-design.md` with the token roles, allowed primitives, forbidden utilities, composition rules, and review checklist; verify every rule matches the implemented base.
- [x] 6.2 Add `frontend/scripts/check-interface-style.ts` rejecting the forbidden utilities with a per-line `// interface-style: allowed — <reason>` escape, wire it into the frontend `lint` script, and verify `bun run lint` fails on a seeded violation and passes after reverting it.
- [x] 6.3 Update `AGENTS.md` Conventions and Read before to make the minimal visual language and `docs/agents/interface-design.md` mandatory for interface work; verify the references resolve.

## 7. Admin navigation model

- [x] 7.1 Replace `ADMIN_SECTIONS` and `ADMIN_CATEGORIES` in `frontend/src/components/admin/permissions.ts` with Infrastructure (Network, Firewalls, Storage, Nodes, Backups), Monitoring (Monitoring, Operations), Servers (VMs, Containers, Docker Images, Operating Systems), Directory (Users, Organizations), Settings (Panel Settings, Virtualization Settings, Container Settings, Access Controls), and Billing (Invoices, Expenses, Products, Payment Gateways, Custom Integrations); add the root Audit Logs entry gated by `log list`; update `admin-shell.tsx` icons and root link; update `frontend/src/features/interface/shell.test.tsx` and `frontend/src/features/admin/screens.test.tsx`; verify those tests pass.
- [x] 7.2 Restructure admin route files into layouts for `/admin/servers/*`, `/admin/settings/*`, and `/admin/billing/*`; add redirects from `/admin/servers`, `/admin/media/templates`, `/admin/media/isos`, `/admin/media/groups`, `/admin/dns`, `/admin/access`, `/admin/panel`, `/admin/platform`, and `/admin/clustering` to their new routes; verify each redirect and its permission guard.

## 8. To-be-constructed areas

- [x] 8.1 Add an inert `AdminPlaceholder` built on `EmptyState` in `frontend/src/components/admin/common.tsx`; add placeholder routes for Monitoring (`/admin/monitoring`), Containers, Docker Images, and Container Settings with no API calls or controls; write red component tests first, then verify they pass.
- [x] 8.2 Add the Billing sidebar mock routes for Invoices, Expenses, Products, Payment Gateways, and Custom Integrations, each rendering the inert placeholder; verify navigation and placeholder tests pass.

## 9. Servers category

- [x] 9.1 Move the admin servers screen to the VMs route (`/admin/servers/vms`), keep owner/organization filters, and add Containers and Docker Images placeholder routes; update the server screen tests.
- [x] 9.2 Add the optional media group artwork override to the `isos` backend domain, app, persistence, and HTTP layers with red tests first; run the focused backend tests and regenerate the OpenAPI client with `just gen-api`.
- [x] 9.3 Build the Operating Systems screen (`/admin/servers/operating-systems`) combining OS Templates and ISOs as stacked sections, a Media Groups management dialog, and the shared ReUI data grid whose identity column shows OS artwork with generic fallback and media group override; write red component tests first, then verify they pass.

## 10. Settings category

- [x] 10.1 Merge General Settings and Panel into Panel Settings (`/admin/settings`) with stacked sections for branding, appearance, authentication, LDAP, throttling, support access, panel hostname, maintenance, updates, certificate, license, database operations, notices, email, hooks, and API credentials; redirect `/admin/panel`; update the settings tests.
- [x] 10.2 Merge Platform virtualization groups and Clustering into Virtualization Settings (`/admin/settings/virtualization`) with stacked sections for plans, VirtAI, recipes, node groups, server groups, imports, baremetal, load balancers, and passthrough; redirect `/admin/platform` and `/admin/clustering`; update the platform and clustering tests.
- [x] 10.3 Move admin Access Control to Settings > Access Controls (`/admin/settings/access-controls`), keep organization roles under organization settings, and add the Container Settings placeholder route; update the access-control and organization tests.

## 11. Directory rebrand

- [x] 11.1 Rename the Access category to Directory with Users and Organizations only; update category labels, icons, and navigation tests so admin roles no longer appear under Directory.

## 12. Network IP groups and DNS

- [x] 12.1 Extend the IP pool domain, app, persistence, and HTTP layers with nameserver 1/2, node/server-group scope, and an idempotent range-add endpoint (`POST /api/v1/ip-pools/{id}/addresses/range` with first and last IP) that fills only missing addresses, validates bounds and subnet membership, and enforces the 5000-address cap; write red backend tests first, verify focused tests, and regenerate the client with `just gen-api`.
- [x] 12.2 Build the IP Groups UI in Network (name, IPv4/IPv6, gateway, netmask, nameservers, node/region scope, First IP/Last IP range or manual add) and fold DNS servers, zones, plans, and domain forwarding into Network as stacked sections; redirect `/admin/dns`; write red component tests first, then verify they pass.

## 13. Verification

- [x] 13.1 Run `just verify` and confirm it is green.

- [x] 13.2 Review the dashboard, servers, settings, admin navigation, placeholders, Operating Systems, Directory, Network IP groups, and Billing in a browser in light and dark at desktop and narrow widths; verify flat surfaces, single accent, opaque chrome, readable contrast, no page-level tabs, and inert placeholders.

## 14. Server-driven data grids and sheet forms

- [ ] 14.1 Push the search predicate and `LIMIT`/`OFFSET` into the persistence adapters for the heavy admin lists and run the focused backend tests (`SearchPageQuery`, its helpers, and unit tests are written in `http-core`; cargo could not run because the Docker socket was unreachable).
- [ ] 14.2 Regenerate the OpenAPI client with `just gen-api` and run `just verify` (`params(SearchPageQuery)` and search filtering are declared on the paginated admin list routes; the frontend already sends the parameters through `fetchPage`).
- [x] 14.3 Add the shadcn `Sheet` primitive to `frontend/src/components/ui/sheet.tsx` and build the shared admin `ResourceTable` with server pagination, debounced search, a `…` row-actions menu, and an add-button slot; write component tests first, then verify they pass.
- [x] 14.4 Convert the Directory and Servers lists (Users, Organizations, Access Control, VMs, Operating Systems, Media Groups) to `ResourceTable` with sheet create/edit forms, row-action menus, delete confirmation, and memoized columns; update their tests.
- [x] 14.5 Convert the Infrastructure, Monitoring, Settings, and Platform lists (Network, Firewalls, Storage, Nodes, Backups, Operations, Clustering, SSO providers, notices, email, hooks, plans, recipes, credentials) to `ResourceTable` with sheet forms and row-action menus; update their tests.
- [ ] 14.6 Finish verification: run `just verify` with the backend container (frontend `bun run test`, `bun run lint`, and `bun run build` are green; docs `interface.md` and `frontend.md` are updated; `DataTable`/`DataGridCard` remain only for non-admin server screens and the cursor-based audit feed).

## 15. Session fixes

- [x] 15.1 Render `ResourceTable` loading with skeleton rows, per-column skeleton cells, and pagination placeholders instead of a spinner; write a red component test first, then verify it passes.
- [x] 15.2 Parse `page` and `per_page` from query strings in `SearchPageQuery` so flattened list queries accept them; add a red router test for `/api/v1/admin/servers` and `/api/v1/servers`.
- [x] 15.3 Place Back to dashboard at the top of the administration sidebar directly below the brand link; write a red shell test first, then verify it passes.
- [x] 15.4 Reorder the account menu to Account, Security, Appearance, Organizations, Admin Dashboard, Theme, API Keys, Language, and Logout with separators between the groups, replace the Admin Dashboard icon, and show Leave Admin Dashboard inside administration; write red shell tests first, then verify they pass.

## 16. Server navigation and pages

- [x] 16.1 Add `GET /api/v1/servers/{id}/audit-logs` with a server audit scope limited to the server's read access, a forced server filter, and hidden client details for non-administrators; write red backend tests first and verify the focused tests.
- [x] 16.2 Regenerate the OpenAPI client with `just gen-api`; the frontend calls the endpoint through the existing audit URL helper and `AuditListResponse` type.
- [x] 16.3 Split the servers area into `/servers/vms` and `/servers/containers`, redirect `/servers` to the virtual machines list, make Servers a collapsible sidebar category with both lists, and fix the kind in the creation dialog; write red component tests first.
- [x] 16.4 Replace the server tab screen with a server-scoped sidebar shell and routes: Console index, Activity Log, Firewall, Access Control, Server settings, plus Rescue for virtual machines; write red component tests first.
- [x] 16.5 Merge the console and VNC settings into the Console page with a VNC/Serial switch defaulting to VNC, move VNC settings into Server settings, replace Power history with Activity Log, and rename Subusers to Access Control; update the tests.
- [x] 16.6 Update `docs/agents/interface.md` and `docs/agents/frontend.md`, then run `openspec validate --all --strict` and the frontend checks.

## 17. Server monitoring and sidebar usage

- [x] 17.1 Remove the global Servers and Settings links from the server sidebar, remove the container Containers page, and add four live usage tiles below the server name and status; write red component tests first.
- [x] 17.2 Add the Monitoring page with stacked CPU, RAM, Disk usage, and Network in/out charts and the five-range selector, sharing the mock monitoring query with the sidebar tiles; write red component tests first.
- [x] 17.3 Simplify the Console page to the console only, update the interface and servers delta specs, design, docs, and e2e screenshot flow, then run the frontend checks and `openspec validate --all --strict`.

## 18. Access control remake

- [x] 18.1 Add the assigned user count to the role API response (`RoleView.assigned_users`) and assert it over HTTP in the role router tests.
- [x] 18.2 Rebuild the admin Access Controls screen as a single roles table with permission and user counts, the permanent Root Admin row, and a role sheet with the role name, tabbed permission categories with select-all, and a node restriction multi-select that accepts nodes or a whole region; write red component tests first, then verify they pass.
- [x] 18.3 Rebuild the server Access Control page with a subuser table, add and edit permission sheets using the tabbed server permission catalog, and remove confirmation; write red component tests first, then verify they pass.
- [x] 18.4 Update the access-control delta specs, design, and interface docs, then run the frontend checks and `openspec validate --all --strict`.
- [x] 18.5 Fix the permission tabs layout by using a compact wrapping tab row, fixed-height triggers, non-stretching tab content, and a selected-count badge inside each tab; assert the tab counter updates in the admin access test.
- [x] 18.6 Show server access from Users and Organizations with a root permission row for the user or organization owner, recognize organization owners in `ServerAccess` for the subuser endpoints, replace the Server Settings ownership transfer form with a to-be-constructed empty state, and cover the UI behavior with component tests.
- [x] 18.7 Replace the tabbed permission selector with a nested checklist grouped by resource or area: each category has a toggle-all checkbox with an indeterminate state and a selected-count badge, with its permissions listed underneath; update the admin and server access tests and specs.

## 19. Container settings cleanup

- [x] 19.1 Show hostname, root password, Reinstall OS, Self-shutdown, Files, Web terminal, and Installers only for virtual machines, keep SFTP for containers, and update the settings tests, servers delta spec, and design; verify the frontend checks and `openspec validate --all --strict`.

## 20. Server pages and settings simplification

- [x] 20.1 Move Volumes and Disks into one server page built on ResourceTable, move Backups to its own page with restore and create actions, reduce Server settings to the Server details card, Danger zone card, and SFTP Credentials card, move Delete out of the header, allow owners to suspend, restrict clone to administrators in the API, update the frontend and backend tests and specs, and run the frontend checks and `openspec validate --all --strict`.

- [x] 20.2 Add the SFTP credentials read endpoint and rebuild the SFTP card with IP, Username, and Password blurred until generated, a reveal toggle, a generate/regenerate button, and a Connect to SFTP link, placing the Danger zone card below it; update the settings tests, servers delta spec, and design, and run the frontend checks and `openspec validate --all --strict`.

- [x] 20.3 Lay out the SFTP card as IP, Username, and Password boxes above a URL box with a side Connect to SFTP button, masking the username in the URL while hidden; update the settings tests, servers delta spec, and design, and run the frontend checks and `openspec validate --all --strict`.

- [x] 20.4 Move the SFTP actions into the card header corner using a shadcn ButtonGroup with a loop-icon Generate/Regenerate button and an eye-icon Show/Hide toggle; update the settings tests, servers delta spec, and design, and run the frontend checks and `openspec validate --all --strict`.

## 21. ResourceTable behavior and advanced search

- [x] 21.1 Add red component tests for the shared table behavior: fit layout without horizontal scroll, empty body text with footer present, consistent footer, generated pinned row-actions column with opt-out, column visibility menu, header actions button group, built-in search button, and advanced search rules sent as structured filters.
- [x] 21.2 Rebuild `ResourceTable` with the shared shell: fit column sizing and truncation, always-rendered footer, empty state inside the table body, generated `rowActions` column with `showRowActions`, `actions` array rendered in a `ButtonGroup`, built-in Search/Advanced search/Columns toolbar, applied-filter chips, and filter schema builder.
- [x] 21.3 Extend the page request and `fetchPage` with the structured `filter` query parameter, and add the shared backend filter parser with allowlisted fields/operators, typed value parsing, and `422` rejection of unknown fields or operators; write red backend tests first.
- [x] 21.4 Migrate every frontend table to the shared shell: replace manual `actions` columns with `rowActions`, replace header action fragments with arrays, remove fixed column sizes and custom empty copy, move filter forms into filter schemas, delete `DataGridCard`, `DataTable`, and `UserRowActions`, and convert the server list table to `ResourceTable`.
- [x] 21.5 Update the interface spec, design, and interface/rest-api agent docs, run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`; report backend checks as blocked when Docker is unreachable.

## 22. Server access merge and power controls

- [x] 22.1 Merge the server Access Control users and organizations into one Accounts ResourceTable with a Type column showing a User or Org badge and icon; write red component tests first, then verify they pass.
- [x] 22.2 Build a dynamic shadcn ButtonGroup power control (Start with Play when stopped, Stop with Pause and Restart when running, destructive Kill while a stop is pending), move the server header to the Console page, and place the power group in the sidebar between the server name and usage tiles; write red component tests first, then verify they pass.
- [x] 22.3 Update the interface and servers delta specs, design, and agent docs, then run the frontend checks and `openspec validate --all --strict`.
- [x] 22.4 Make the power button group controls equal width and neutral gray (outline), leaving only Kill destructive; write red tests first, then verify.

## 23. Firewall modes and inline rule editing

- [x] 23.1 Write red component tests for the server firewall page's Simple and Advanced modes: allow a port, remove a port, disable after confirmation, inline field editing with Action and Protocol selects, add and remove rules, and the API error; verify they fail first.
- [x] 23.2 Add the `editable` prop to `ResourceTable` to skip cell truncation for inline editor cells; write a red component test first, then verify it passes.
- [x] 23.3 Rebuild the server Firewall page with Simple and Advanced modes, inline-editable Advanced cells that save the full rule list without a sheet, and a confirmation dialog for disabling the firewall; update the firewall route import, delta spec, design, and agent docs.
- [x] 23.4 Run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`; report `just verify` as blocked when Docker is unreachable.

## 24. Firewall sheet and Edit/Save refinement

- [x] 24.1 Update the firewall tests first: simple mode Add rule sheet with presets and error handling, Are you sure? disable confirmation, advanced Edit/Save flow, staged add/remove until Save, and save failure; verify red then green.
- [x] 24.2 Move Simple mode's add form into a `FormSheet` opened from the Add rule table action with port presets, and move Disable firewall into the table actions with an Are you sure? `AlertDialog`.
- [x] 24.3 Make Advanced mode read-only until Edit, switch cells to inline editors in edit mode, stage Add rule and Remove locally, and persist the full rule list on Save.
- [x] 24.4 Update the servers delta spec, design, and agent docs, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 25. Firewall header controls

- [x] 25.1 Add red tests for the icon mode button group, Disable firewall beside it in the page header, and disabling the firewall from Advanced mode; verify red then green.
- [x] 25.2 Replace the Simple/Advanced fieldset with a shadcn `ButtonGroup` with icons, move Disable firewall beside it in the page header for both modes, and keep the Are you sure? `AlertDialog`.
- [x] 25.3 Update the servers delta spec, design, and frontend docs, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 26. Table action icons

- [x] 26.1 Require an icon on every `ResourceTable` header action and row action, render it before the label, and add icons to every table action across the administration and server screens; write the red resource table assertions first.
- [x] 26.2 Update the interface delta spec, design, and interface agent doc, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 27. Neutral table actions

- [x] 27.1 Default `ResourceTable` header actions to the neutral outline variant, keep the firewall Save action primary, and add a red assertion for the default action variant; verify red then green.
- [x] 27.2 Update the interface delta spec, design, and interface agent doc, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 28. Pelican parity merge (origin/main PR #19)

- [x] 28.1 Merge `origin/main` into the branch and resolve conflicts on the decisions approved for D1–D8; regenerate `frontend/src/routeTree.gen.ts` with the router generator.
- [x] 28.2 Resolve backend conflicts keeping HEAD's IP groups, media artwork, role `assigned_users`, server audit feed, SFTP read endpoint, and the approved clone/suspend/access semantics alongside origin/main's parity endpoints; regenerate `backend/openapi.json` and the frontend client with `just gen-api`.
- [x] 28.3 Adapt every HEAD frontend call site and test mock to origin/main's paged response envelopes and the approved query contract (power actions, addresses, volumes, disks, backups, pool addresses, alerts, notices, credentials, email templates, hooks, SSO providers, passkeys).
- [x] 28.4 Merge origin/main's shared frontend systems (English-only per D1, extensions, render hooks, installer, branding display width and navigation layout, appearance console preferences) into HEAD's root providers, shells, and routes without regressing HEAD's navigation, account menu, or opaque chrome.
- [x] 28.5 Merge origin/main's admin capabilities into HEAD's categories and `ResourceTable`/`FormSheet` stack per D4, including notices audience/editing, panel update status and restore confirmation, backup destinations credentials and extra sections, node detail route, and runtime settings.
- [x] 28.6 Merge origin/main's server capabilities into HEAD's server-scoped sidebar and routed pages per D3, including `ServerAccess` gating, console command history/preferences, files, schedules, databases, mounts, allocations, startup, notifications, transfers, webhooks, and the retained backup behavior.
- [x] 28.7 Adapt origin/main's admin and server tests and e2e specs (`parity-screens`, `panel`, `backups`, `node-detail`, `extensions`, `extension-points`, `render-hooks`, `access-views`, `files-tab`, `parity-tabs`, `flow.spec`, `parity.spec`) to the merged routes, sheets, and copy; update OpenSpec deltas, design, and agent docs.
- [ ] 28.8 Final verification: frontend `bun run lint`, `bun run test`, and `bun run build` are green; backend workspace tests and clippy are green; `openspec validate --all --strict` passes. `just verify` (and Playwright e2e) remain blocked because the Docker socket is unreachable.

## 29. Server pages consolidation

- [x] 29.1 Merge the Mounts page into the server Volumes & Disks page: remove the Mounts route and sidebar entry, list mounts with volumes and disks in one ResourceTable, add Attach mount and Detach mount actions gated by `mount.update`, keep volume and disk requests gated by full access and `storage view`, allow mount-only subusers to open the page, and update the navigation, parity, and access tests, servers delta spec, and design.
- [x] 29.2 Remove the server Transfers page and route from the sidebar, update the tests, specs, and docs, and have a subagent create the `add-server-transfers` OpenSpec proposal for a future correct implementation.
- [x] 29.3 Replace the server Notifications and Webhooks pages with one Notifications card holding the server webhooks ResourceTable in Server Settings between SFTP Credentials and Danger zone for callers holding `log list`, remove both routes and sidebar entries, and update the tests, specs, and docs; have a subagent create the `add-server-notifications` OpenSpec proposal for the unified notifications system.
- [x] 29.4 Update the interface and servers delta specs, design, and agent docs, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 30. Network page and notifications placeholder

- [x] 30.1 Replace the Server settings Notifications card with a to-be-constructed placeholder: keep the card header visible and blur the data rows under a To be constructed empty state, and update the settings tests, servers delta spec, design, and agent docs.
- [x] 30.2 Unify the Firewall and Allocations pages into one Network server page with stacked Firewall and Allocations cards gated by full access and `allocation.read`, place the Firewall mode controls and Disable firewall in the Firewall card header, remove both sidebar entries and routes, and update the firewall, navigation, and access tests, delta specs, design, and agent docs.
- [x] 30.3 Run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 31. Admin consolidation

- [x] 31.1 Fix the admin sidebar so the active category can be collapsed after toggling and navigating only opens the destination category; write the red shell test first, then verify it passes.
- [x] 31.2 Unify Logs, Activity, Operations, and Audit Logs into one Activity Logs screen under Monitoring with permission-gated stacked sections and redirects from the old routes; remove the root Audit Logs link and write the red component tests first.
- [x] 31.3 Merge Mounts into the admin Storage screen with permission-gated sections, remove the Mounts section and route with a redirect, and write the red component tests first.
- [x] 31.4 Remove the Extensions screen, route, Settings entry, and dead hub/management/settings components and tests, redirect `/admin/extensions` to Panel Settings, and have a subagent record the future Extensions capability in `add-agent-access`.
- [x] 31.5 Record the admin Webhooks leftovers in the `add-server-notifications` change.
- [x] 31.6 Update the interface, admin-console, and audit-logs delta specs, design, and agent docs, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 32. Storage, Network, and Firewalls cleanup

- [x] 32.1 Write red frontend tests for the unified Storages table: one table combining storage pools, storage servers, volumes, and orphaned disks with Type badges, per-type row actions, permission scoping (volume-only and mount-only callers), and no separate resource tables; verify they fail first.
- [x] 32.2 Rebuild the admin Storage screen as one Storages `ResourceTable` merging the four endpoints with `filterItems` paging and per-type actions, keeping the Mounts section below; verify the storage tests pass.
- [x] 32.3 Write red frontend tests for the Network cleanup and Firewalls placeholder: only IP Groups, pool addresses, and IPv6 subnets render and request, no DNS, VPC, security-group, or PTR surfaces or requests, the server create dialog has no VPC field, and `/admin/firewall` shows the to-be-constructed empty state over a blurred inert table with no API calls; verify they fail first.
- [x] 32.4 Remove the DNS sections, VPCs, security groups, PTR action, and server-create VPC selector, delete `components/admin/dns-sections.tsx`, drop `dns list` from the Network nav permission, and rebuild the Firewalls screen as the to-be-constructed placeholder; verify the tests pass.
- [x] 32.5 Update the delta specs, design, and agent docs, create the `add-domain-name-server-records` and `add-node-firewall` OpenSpec changes, and run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`; report backend checks as blocked when Docker is unreachable.

## 33. IP group and IPv6 subnet forms

- [x] 33.1 Write red backend tests: domain pool and IPv6 subnet settings (node groups replace server groups, rename, scope replacement, serde defaults), service tests (create with addresses, update pool, remove free vs assigned address, node-group-aware pool and IPv6 selection, IPv6 settings and update), and router tests (node groups in IP pool payloads, `PUT /api/v1/ip-pools/{id}`, `DELETE /api/v1/ip-pools/{id}/addresses/{address_id}`, IPv6 create/update with nameservers, nodes, node groups, netmask, and allocated addresses); verify they fail first.
- [x] 33.2 Implement the backend changes: `NodeGroupId` and node groups on `IpPool`, settings setters, create-with-addresses, pool update and address removal service and HTTP routes, IPv6 subnet fields and update route, node-group-aware pool and subnet resolution in `NetworkingService`, and wiring of the node group repository at every composition root; verify the backend tests pass.
- [x] 33.3 Regenerate `backend/openapi.json` and the frontend TypeScript client, and add the shadcn Base UI combobox primitive plus the admin `MultiCombobox` form field.
- [x] 33.4 Write red frontend tests: node and node-group multiple comboboxes with chips and no server group field, IP group sheet staging range and manual addresses with per-row removal, edit sheet live addresses with remove for free addresses only, IPv6 subnet form parity fields and read-only allocated addresses, and updated table columns; verify they fail first.
- [x] 33.5 Rebuild the admin Network screen and its IP group and IPv6 subnet sheets, then run the frontend tests, `bun run lint`, `bun run build`, backend checks where the toolchain is reachable, and `openspec validate --all --strict`.

## 34. Unified multi-value input

- [x] 34.1 Write a red component test for the shared multi-value input: chips for each value, comma and newline paste splitting, Enter and blur commit, Backspace removal, option suggestions, and custom-entry gating; verify it fails first.
- [x] 34.2 Add the shared `MultiValueInput` in `frontend/src/components/interface/multi-value-input.tsx` and migrate every comma-separated input and multiple-selection control to it: backup and database host nodes, egg images, startup commands, features, tags, and rules, SSO scopes, webhook events, API key permissions, server tags, file compress sources, network IP group and IPv6 node and node-group scope, and role node restrictions; remove `MultiCombobox` and the dropdown-based node restriction UI; verify the focused component tests pass.
- [x] 34.3 Update the interface delta spec, design, and agent docs, then run the frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.


## 35. Settings pages, SSO, mail, webhooks, and extension removal

- [x] 35.1 Make admin section links match exact paths so a Settings subpage selects only its own section; write the red shell test first, then verify it passes.
- [x] 35.2 Remove Authentication providers from Panel Settings, add the Social Logins page for panel-wide social and OIDC providers, keep organization SSO in organization settings, and make sign-in email-first with `/api/v1/sso/discovery`; write the red component tests first, then verify they pass.
- [x] 35.3 Add the Mail page with a to-be-constructed SMTP configuration placeholder, mail notification toggles saved through `PUT /api/v1/settings`, and the email templates table; have a subagent create the `add-mail-settings` OpenSpec proposal; verify the red tests turn green.
- [x] 35.4 Remove Hostname, Panel information, TLS certificate, Database tools, License, Cloud setup, Support access, and Hooks from Panel Settings and delete their dead components; verify the settings tests pass.
- [x] 35.5 Remove the frontend Extensions system, render hooks, extension admin screens, catch-all route, `/admin/extensions` route, and admin Hooks screen; have a subagent create the `add-extensions` OpenSpec proposal and remove the duplicate from `add-agent-access`; verify no extension points request is made.
- [x] 35.6 Make the admin Webhooks screen a to-be-constructed placeholder over a blurred inert table with no API calls and record the future unified screen in `add-server-notifications`; verify the placeholder test passes.
- [x] 35.7 Update the delta specs, design, and agent docs, then run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.


## 36. Admin organization SSO management

- [x] 36.1 Write red component tests for the admin Organizations inspect sheet showing the Organization SSO section, creating an organization-scoped provider, and hiding the section without SSO read permission.
- [x] 36.2 Embed `OrganizationSsoProviders` in the admin organization inspect sheet gated by SSO read permission and gate its add/remove controls by create/delete permission; verify the focused tests pass.
- [x] 36.3 Update the admin-console and sso delta specs, design, and frontend agent doc, then run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 37. Shared frontend building blocks and guard

- [x] 37.1 Add red tests and implement the shared primitives: `ConfirmDialog`, `PasswordInput`, `ErrorAlert`/`ErrorText`/`LoadingText`, `SettingsCard`, `SettingsGroup` error and surface options, `StatusBadge` with shared tone helpers, the admin `Field` child wrapper, `clientPage`, the `tableColumns` column factory, `useQueryData`, and `useDraftSheet`.
- [x] 37.2 Migrate every hand-rolled copy to the shared blocks: destructive `AlertDialog` blocks to `ConfirmDialog`, data-grid columns to `tableColumns`, local paging copies to `clientPage`, label wrappers to `Field`, password toggles to `PasswordInput`, alert/loading paragraphs to `ErrorText`/`LoadingText`, `Section` to `SettingsGroup`, query `try/catch` wrappers to `useQueryData`, settings cards to `SettingsCard`, and status badges to `StatusBadge`; keep the two-factor dialogs as explicit exceptions.
- [x] 37.3 Add `frontend/scripts/check-shared-components.ts`, wire it into `bun run lint`, document the rules and escape comment in `docs/agents/interface-design.md` and `docs/agents/frontend.md`, and verify the guard fails on a seeded violation and passes after removing it.
- [x] 37.4 Run `bun run lint`, the frontend tests, `bun run build`, and `openspec validate --all --strict`; report `just verify` as blocked when Docker is unreachable.
- [x] 37.5 Add `frontend/scripts/check-component-duplication.ts` with unit tests for JSX-block detection, ignored shared-primitive roots, nested-block suppression, and the escape comment; wire it into `bun run lint`, typecheck scripts through `tsconfig.node.json`, and document the rule in `docs/agents/interface-design.md` and `docs/agents/frontend.md`.
- [x] 37.6 Extract the components the new guard reported: `HostPortFields` in the installer, `AssociationSection` in mounts, `SwitchSettingRow` in the user edit dialog, `LogPanelHeader` in panel logs, `InvitationSummary` shared by the invitation list and row, and drop the redundant SelectInput wrappers in VirtAI.
- [x] 37.7 Verify the duplication guard fails on a seeded repeated block, then run `bun run lint`, `bun run test`, `bun run build`, and `just verify`.

## 38. Explicit SSO action and remembered sessions

- [x] 38.1 Write red frontend tests for the standard email-or-username and password form, the explicit "Sign in with SSO" discovery step, the no-provider message, and `remember_me: true` on login; verify they fail first.
- [x] 38.2 Restore the standard sign-in form, add the explicit SSO step, drop the remember-me checkbox, and send remembered logins from the session hook; verify the focused tests pass.
- [x] 38.3 Set the session cookie `Max-Age` to the configured remembered-session lifetime and make two-factor verification and SSO logins remembered; add the backend regression tests.
- [ ] 38.4 Run the focused backend tests and `just verify`; blocked because the Docker socket is not accessible in this environment.
- [x] 38.5 Update the sso and sessions delta specs, design, and frontend agent doc; run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 39. Settings split and administration search

- [x] 39.1 Add red frontend tests for the sidebar search field placement, universal search request, result labels, navigation to the matching screen, the updated Settings navigation, the split Panel Settings content, the Limits & Security page, the API Credentials route, and the real Container Settings page; add a red backend test for IP pool name search hits.
- [x] 39.2 Add IP pool name hits to the panel search service and build the administration sidebar search field that queries `/api/v1/search`, labels hits by kind, and routes to the matching screen; remove the Search card from Panel Settings.
- [x] 39.3 Split Panel Settings: keep branding, appearance, display and navigation, language, LDAP, operations, notices, and panel operations; build the Container Settings page for allocation, client, and server behavior settings; build the Limits & Security page; add the API Credentials route and Settings navigation entries.
- [x] 39.4 Update the interface, admin-console, and panel-operations delta specs, design, tasks, and agent docs, then run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 40. Settings cleanup follow-up and API placeholders

- [x] 40.1 Add red frontend tests for the inert API Credentials and API keys placeholders, grouped Limits & Security cards with the Notifications placeholder, the MB file edit limit without random database host, the Databases region/node combobox, and the removal of VPS plans, User plans, and VirtAI; create the future `add-api-access` OpenSpec change.
- [x] 40.2 Replace every API keys/credentials UI surface with inert to-be-constructed placeholders and remove the API endpoints table; keep navigation entries and backend endpoints, update focused tests, and validate `add-api-access` strictly.
- [x] 40.3 Split Limits & Security into Container limits and Login security cards and make Notifications an inert placeholder owned by `add-server-notifications`; remove webhook timeout and retention controls from Limits & Security and Panel Settings.
- [x] 40.4 Show the Container Settings file edit limit in MB, remove random database host, and update the Databases sheet to add a database with a Regions and nodes multi-select combobox.
- [x] 40.5 Remove VPS plans, User plans, and VirtAI from Virtualization Settings and delete the obsolete plans and VirtAI components; keep backend routes because the backend container toolchain is unavailable to regenerate OpenAPI and the client.
- [x] 40.6 Update the minimal-interface delta specs, design, proposal, tasks, and agent docs, then run focused frontend tests, the full frontend test suite, lint, format check, build, openspec validation, and backend format check.

## 41. Final settings consolidation

- [x] 41.1 Update the frontend tests for one Panel Settings save, the Authentication page with LDAP, the Limits & Security Activity and Maintenance cards, and the removal of update controls and update requests.
- [x] 41.2 Combine branding, appearance, and display settings under one Save button in Panel Settings; remove LDAP, operations, maintenance, update controls, and dashboard update entry from Panel Settings.
- [x] 41.3 Move LDAP directory authentication into the rebranded Authentication page alongside social providers, rename the route to `/admin/settings/authentication`, and redirect `/admin/settings/social-logins`.
- [x] 41.4 Move activity retention and hide administrator activity into Limits & Security, add the Maintenance toggle there, and remove all update controls and update status requests.
- [x] 41.5 Update the interface, admin-console, and sso delta specs, design, proposal, and agent docs, then run focused frontend tests, the full frontend test suite, lint, format check, build, and OpenSpec validation.

## 42. Monitoring range Select and unified Backups

- [x] 42.1 Update the monitoring test and replace the range button row with a shadcn Select labelled Time range, then verify the focused test passes.
- [x] 42.2 Update the navigation and backups tests for Backups under Servers, Backup Settings under Settings, the unified Server backups table, Backend DB backups, and no backup plans or settings requests on Backups; verify they fail first and pass after the implementation.
- [x] 42.3 Move Backups to the Servers category, add Backup Settings at `/admin/settings/backups`, rebuild `/admin/backups` as unified Server backups and Backend DB backups tables, delete the obsolete backup extra sections, and update the e2e parity navigation.
- [x] 42.4 Update the minimal-interface delta specs, design, proposal, tasks, and agent docs, then run focused frontend tests, lint, format check, build, and OpenSpec validation.

## 43. Kind-specific server creation dialog

- [x] 43.1 Write red component tests for the kind-specific creation dialog: the container dialog asks Pelican's fields and no ISO, Hostname, Plan, or IPv6, the virtual machine dialog keeps ISO, and the container request carries its limits with no VM-only fields; verify they fail first.
- [x] 43.2 Split the server creation dialog by kind in `frontend/src/features/servers/list.tsx` and submit the container limits; verify the focused tests pass.
- [x] 43.3 Update the servers delta spec, design, and frontend agent doc, then run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 44. Template virtualization kind

- [x] 44.1 Write red backend tests: template kind parses `vm` and `container` and defaults to `vm` for legacy payloads, template create rejects a missing or unknown kind with 422, the template view carries the kind and the list filters by it, and server creation rejects a template whose kind does not match the server kind with 422; verify they fail first.
- [x] 44.2 Implement the backend template kind: domain enum and template field, service create and list filter, HTTP create/view/list, server create kind check, and regenerate `backend/openapi.json` and the frontend client; verify the backend tests pass.
- [x] 44.3 Write red frontend tests: the admin template sheet asks for the kind and sends it, the template table shows it, and the container and VM creation dialogs list only templates of their kind; verify they fail first.
- [x] 44.4 Implement the frontend template kind field, table column, and kind-filtered creation dialog options, update the frontend agent doc, and run the focused tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 45. Pelican egg import

- [x] 45.1 Write red backend tests for Pelican egg import: a Pelican JSON document maps its nested configuration and pipe rules, rewrites reserved environment names, drops base64 icons, rejects an unknown `meta.version`, and imports through the document, URL, and catalog paths; verify they fail first.
- [x] 45.2 Implement Pelican egg normalization in the egg document importer and the `/eggs/import` handler; verify the backend tests pass.
- [x] 45.3 Add a red frontend test and update the admin Eggs import sheet copy and payload for Pelican documents; verify the focused test passes.

## 46. Egg catalog repository

- [x] 46.1 Write red backend tests for the catalog repository: setting a URL refreshes from it and remembers it, refresh reuses the remembered URL, a failed set leaves the catalog and URL unchanged, and the HTTP source endpoints expose and update the URL with permission checks; verify they fail first.
- [x] 46.2 Implement the catalog source URL in the domain source trait, catalog service, and HTTP routes; verify the backend tests pass.
- [x] 46.3 Add a red frontend test and a repository form in the admin Eggs screen that saves the URL and refreshes the catalog; regenerate the client, update the specs and docs, and run the focused tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 47. Pelican default catalog and repository discovery

- [x] 47.1 Write red backend tests: a Pelican `nests` index parses into entries with slug identifiers, nest tags, versions, and download URLs, duplicate names receive suffixes, GitHub repository URLs parse, a Pelican YAML egg imports, a GitHub repository crawl indexes only egg documents, and a repository without eggs leaves the catalog unchanged; verify they fail first.
- [x] 47.2 Implement the Pelican index parser, GitHub URL parser, repository document port and fake, YAML document parsing and normalization, and repository discovery in the catalog service (preferring Pelican eggs over Pterodactyl duplicates); verify the domain and app tests pass.
- [x] 47.3 Implement the GitHub organization and repository crawl in the HTTP catalog source, default the catalog to Pelican's index, and convert GitHub blob URLs to raw document URLs; verify the adapter and HTTP tests pass.
- [x] 47.4 Update the admin repository sheet copy and test for GitHub repository URLs, update the eggs spec, design, tasks, and frontend doc, and run the focused tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.
- [x] 47.5 Write a red test for a Pelican YAML egg whose variable has empty-map `rules` (as exported by the Minecraft eggs) and normalize empty-map or null `rules` to an empty list; verify the test passes and run the backend tests, lint, and `openspec validate --all --strict`.

## 48. Container list as Wings egg servers

- [x] 48.1 Write red frontend tests: the Servers category links Containers to `/servers/containers`, and the containers list's creation dialog asks Pelican's fields with an Egg select and a Startup command select from the egg's commands (no Template, ISO, Hostname, Plan, or IPv6) and creates kind `game` with `egg_id` and `startup`; verify they fail first.
- [x] 48.2 Implement the containers list as Wings game servers: fetch eggs for the dialog, render the Egg and Startup command fields with the Pelican limits, send the game creation payload, drop the Incus container dialog and any separate game server route, and keep the VM dialog with VM templates only; update the servers and interface specs, the frontend doc, and verify the focused tests, `bun run test`, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 49. Minecraft server provisioning fixes

- [x] 49.1 Write red backend tests: a Pelican YAML egg keeps its declared Docker image order, and a game server whose egg declares the `eula` feature receives an install script that writes `eula.txt`; verify they fail first.
- [x] 49.2 Implement document-order preservation for `serde_json` values and the EULA install-script write for eggs declaring the `eula` feature; verify the backend tests pass.
- [x] 49.3 Write a red frontend test for the Docker image select in the container dialog (options from the selected egg, chosen image sent in the create request), implement it, update the specs, design, tasks, and frontend doc, and verify `bun run test`, `bun run lint`, `bun run build`, `just test`, `just lint`, and `openspec validate --all --strict`.

## 50. Design drift enforcement

- [x] 50.1 Remove the slide, zoom, scale, and drawer-easing animations and motion tokens; add the motion rules to `leaf/interface-style` with red tests and document the motion contract in `docs/agents/interface-design.md`.
- [x] 50.2 Add the `leaf/server-paging` and page-level tabs guards with red tests, migrate the single-endpoint lists (server backups, schedules, webhooks, node allocations, node servers, node transfer batches, authentication providers, organization SSO providers) to server paging, and add the server filter fields they need with red backend tests.
- [x] 50.3 Remove the per-screen table empty copy so every table renders "This table has no data.", and tighten the verbose and duplicated screen copy.
- [x] 50.4 Strengthen `AGENTS.md` with the archive, one-change-per-feature, design-contract, and blocked-task rules, document the new guards in the interface and frontend agent docs, and wire `openspec validate --all --strict` into `just verify` through `just spec-check`.

## 51. Full-size server console

- [x] 51.1 Tighten the terminal mock to reject an undefined `rows` option and verify the console tests fail first with the xterm `rows must be numeric` error.
- [x] 51.2 Omit the `rows` option when the account has no preference, refit the terminal on container resize, make the console page, card, terminal, and server shell fill the available width and height, and add tests that the terminal stretches and the console route uses the full shell width; verify the focused tests pass.
- [x] 51.3 Update the console delta spec, design, and frontend agent doc, then run the focused frontend tests, `bun run lint`, `bun run build`, and `openspec validate --all --strict`.

## 52. Restart recovery and Pelican-style console page

- [x] 52.1 Write a red backend test that a successful restart leaves a running server running with a completed power record; verify it fails with the server in the error state first.
- [x] 52.2 Keep a restarted server running in the power job instead of re-applying the running transition, and verify the app-servers tests pass.
- [x] 52.3 Add frontend tests for the console page details, primary address, copy and download actions, and implement the Console page header, details grid, and console panel with its header, output actions, and prompt input; verify the focused tests pass.
- [x] 52.4 Update the console and servers specs, design, frontend agent doc, and tasks, then run the focused frontend and backend tests, `bun run lint`, `bun run build`, `bun run format:check`, and `openspec validate --all --strict`.

## 53. Console output survives a reload

- [x] 53.1 Write a red router test that a second console connection receives the output the first connection saw, and verify it fails waiting for the scrollback.
- [x] 53.2 Keep a bounded in-memory console scrollback per server in the server service, replay it when a console connects, and record output from one connection so two tabs do not duplicate it; add unit tests for the byte cap, server cap, and recorder handover.
- [x] 53.3 Show the server stream only when a command is submitted, so the response is not written twice, and update the console command test.
- [x] 53.4 Update the console delta spec, design, frontend agent doc, and tasks, then run the focused frontend and backend tests, `bun run lint`, `bun run build`, `bun run format:check`, `cargo clippy`, and `openspec validate --all --strict`.
