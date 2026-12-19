# Interface

The panel's shared interface patterns live in `frontend/src/components/interface/` and are backed by [the interface specification](../../openspec/specs/interface/spec.md). Read that specification before adding a screen, component, navigation entry, or shell change.

## Shells

`frontend/src/routes/_app.tsx` chooses the shell from the pathname. Normal screens render inside `AppShell` (`components/interface/app-shell.tsx`): a sidebar with the brand home link, primary navigation (a collapsible Servers category with Virtual machines and Containers, plus Settings) and the organization switcher at the bottom, a topbar with the icon-only account menu, and the page body. The Dashboard is not a sidebar entry; clicking the brand name or logo opens it. The account menu lists Account, Security, Appearance, Organizations, Admin Dashboard (Leave Admin Dashboard inside administration), Theme, API Keys, Language, and Logout, with separators after Organizations, after the administration entry, and before Logout. Server detail routes render inside `ServerShell` (`components/interface/server-shell.tsx`): the brand link, Back to servers, the server name and status, a dynamic power button group, four live usage tiles (CPU, RAM, Disk usage, Network in/out) below the power controls, the server's page links (Console, Monitoring, Activity Log, Firewall, Access Control, Volumes & Disks, Backups, Server settings, plus Rescue for VMs), and the organization switcher; the server sidebar does not repeat the global Servers and Settings links, and containers have no Containers page. The server header (name, status badges, and power button group) renders only on the Console page; other server pages keep the sidebar's power group. Administration routes (`/admin` and `/admin/*`) render inside `AdminShell` (`components/interface/admin-shell.tsx`), which replaces the normal sidebar and organization switcher with category-based admin navigation, uses the brand link as the administration home, and places Back to dashboard directly below the brand link at the top of the sidebar.

Do not render a second sidebar inside a page, add an Overview entry to the admin sidebar, or put an administration link in the topbar. Add admin sections to `ADMIN_SECTIONS` and place them in a category in `ADMIN_CATEGORIES` in `components/admin/permissions.ts`; root links such as Audit Logs go in `ADMIN_ROOT_SECTIONS`. The shell filters all three by the caller's permissions. Categories are Infrastructure (Network, Firewalls, Storage, Nodes, Backups), Monitoring (Monitoring, Operations), Servers (VMs, Containers, Docker Images, Operating Systems), Directory (Users, Organizations), Settings (Panel Settings, Virtualization Settings, Container Settings, Access Controls), and Billing (Invoices, Expenses, Products, Payment Gateways, Custom Integrations). The Dashboard and administration overview are operational metric pages, not category summaries.

## Data grids and identity

Administration and server lists use `ResourceTable` from `features/admin/resource-table.tsx`: a server-paged ReUI grid that owns its card header, toolbar, table body, empty state, and pagination footer. It fits its container without horizontal scrolling, truncates long cells, renders "This table has no data." in the table body when empty while keeping the footer, generates the `…` row-actions column at the end of each row from `rowActions` (`showRowActions={false}` disables it) without a pinned separator, renders toolbar controls and header `actions` in one shadcn `ButtonGroup`, and provides built-in Search, Advanced search, and Columns controls. Every table gets Advanced search by deriving default filter fields from its columns; screens pass explicit `filters` (`key`, `label`, `type`, optional `operators` and `options`) when a column's display differs from the endpoint's field name or needs options. Screens pass memoized `columns` and a `query` function that calls the resource's own endpoint through `fetchPage` (`features/admin/query.ts`) with `page`, `per_page`, `search`, and optional structured `filter`; there is no generic query endpoint, and permission and visibility checks stay on the dedicated route. Memoize the `columns` array with `useMemo`: TanStack Table v9 remodels rows when the column array identity changes and remounts row DOM. Create and edit forms open in a side `Sheet` via `FormSheet` from an `Add …` action in the grid header; do not stack an always-visible `FormRow` above a grid. Put row actions in `rowActions`, not a hand-written actions column, with Delete last and confirm destructive actions in an `AlertDialog`. While the first page loads, the grid shows skeleton rows and pagination placeholders; later pages and searches keep the previous rows visible while refetching. Rows for accounts and organization members show `UserAvatar` beside the identity; do not render raw user ids when the account is available. Operating Systems rows show OS artwork instead of avatars: media group artwork wins, then automatic distribution artwork, then the generic fallback. The server Activity Log uses `AuditLogView` from `features/audit/audit-log.tsx` with the `{ kind: "server", serverId }` scope, backed by `GET /api/v1/servers/{id}/audit-logs`. Server Monitoring and the sidebar usage tiles share `useServerMonitoring` in `features/servers/monitoring.ts`; it returns mock series until a backend history endpoint exists, so replace that query function rather than the chart components. Monitoring charts use the shadcn `components/ui/chart` wrapper with the `--chart-1` through `--chart-5` tokens.

Every `RowAction` and `ResourceTableAction` requires an `icon`; the table renders it before the label in both the row overflow menu and the header action button. Header actions default to the neutral outline style; pass `variant: "default"` only for an explicitly primary action.

Pass `editable` to `ResourceTable` when cells render inline editors: it skips cell truncation so inputs and selects keep their focus ring and popover anchors, and the screen edits rows in place instead of opening a `FormSheet` (the server Firewall page's Advanced mode does this behind Edit and Save actions).

## Shared primitives

Import primitives from `@/components/interface/primitives` instead of recreating them:

- `PageHeader` — the title, optional description, and right-aligned actions at the top of a screen.
- `Surface` — the bordered neutral container used for cards, forms, and tables.
- `SettingsGroup` and `SettingsRow` — a titled group of rows with the label and description on the left and the control on the right.
- `EmptyState` — a centered icon, title, description, and optional action for a missing list or unconfigured feature.
- `StatCard` — a compact summary card whose semantic tone (`neutral`, `accent`, `info`, `success`, `warning`, `destructive`) is reserved for the key detail.
- `PermissionList` — a nested permission checklist grouped by resource or server permission area, with a category toggle-all checkbox and selected-count badge, shared by the admin role sheet and the server subuser sheets.

Keep most surfaces neutral and use color for status, primary values, and key actions. Use the semantic tokens from `frontend/src/index.css` (`success`, `warning`, `info`, `destructive`, `accent`) rather than hard-coded palette colors; installation branding owns `primary` and `accent`.

## Navigation and tabs

Do not use `Tabs` or tab-like horizontal strips for page-level navigation. Use vertical navigation link lists for settings and organization views, the server-scoped sidebar for server pages, stacked sections for a long settings page (Panel Settings, Virtualization Settings, and Server settings), and collapsible category buttons with nested links in the administration and normal sidebars. Server pages are routes selected from the server sidebar, not tabs.

## Customization

Branding is fetched before authentication by `BrandingProvider` and applied to both shells and the sign-in view. Administrators change site name, logo, favicon, colors, default and forced themes, light and dark availability, avatar provider, and attribution visibility from Panel Settings. Never hard-code the site name, logo, or colors in a screen; read them from `useBranding()` or the CSS tokens.

## Adding a screen

1. Decide whether the screen belongs to the normal shell or the administration shell; use the existing route layout and guard.
2. Start with `PageHeader` and compose the body from `Surface`, `SettingsGroup`/`SettingsRow`, `EmptyState`, and `StatCard` as appropriate.
3. Gate admin sections and controls by the caller's permissions and do not render controls whose backend endpoint does not exist. Declared to-be-constructed areas use `AdminPlaceholder`: an inert `EmptyState` with no API calls and no controls.
4. Add a browser-level or component test covering the observable behavior, update the owning OpenSpec capability when behavior changes, and run `just verify`.

## Audit views

Administrators with `log list` reach the Audit Logs screen from the root Audit Logs navigation link outside the admin categories (`/admin/audit-logs`); the Operations screen itself has no audit table or prune form. The screen uses server-side filters, the shared data grid, cursor navigation, and an entry detail view showing actor, organization, subjects, changes, properties, address, token, correlation id, and outcome. Organization settings provide an Audit Log link for members (owners and admins see the full log; regular members see their own entries as filtered by the API), and account settings provide an Activity view backed by `/me/audit-logs`. No audit view renders delete, prune, or edit controls.
