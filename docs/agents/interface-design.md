# Interface design

The shared visual language for every Leaf screen: neutral flat surfaces, one radius scale, and color reserved for status and key values. The Leaf Oxlint plugin in `frontend/scripts/oxlint-plugin-leaf.ts` exposes `leaf/interface-style` for the forbidden-utility list in TS/TSX, `leaf/shared-components` for the shared building blocks, `leaf/component-duplication` for repeated JSX blocks, and `leaf/server-paging` for server-driven data grids, all through `bun run lint`. `frontend/scripts/check-interface-style-css.ts` applies the same `leaf/interface-style` rule list to CSS through PostCSS, sharing the patterns from `frontend/scripts/interface-style-rules.ts`.

## Token roles

- **Neutral surfaces:** `background`, `card`, `sidebar`, `border`, and `muted` live in `frontend/src/index.css`. `card` and `sidebar` alias `background`, so regions separate with borders rather than shadows or tints.
- **Branding-owned color:** `primary` and `accent` come from installation branding. `lib/branding.tsx` writes one readable shade per theme (`--brand-primary-light`, `--brand-primary-dark`, and so on), and `index.css` picks the active one. A color under 3:1 against the theme background renders in a lighter or darker shade of the same hue; the saved color never changes. Use them for primary actions and selection only; never hardcode accent colors in screens.
- **Semantic color:** `success`, `warning`, `info`, and `destructive` keep their hue and are allowed only on status text, status dots, compact status badges, and metric values. They never fill card or row backgrounds.
- **Radius:** `--radius` is `0.375rem`; surfaces and controls use `rounded-md`, small elements use `rounded-sm`. Do not use `rounded-xl` or larger in application components.
- **Type scale:** page title `text-xl font-semibold tracking-tight`, section title `text-sm font-medium`, body `text-sm`, meta `text-xs text-muted-foreground`.

## Motion

Motion is limited to brief color or opacity feedback. Overlays, menus, dialogs, sheets, sidebars, and step transitions fade or change color; they never slide, zoom, scale, or transition transforms. Loading indicators such as spinners and skeletons may pulse or spin. The one exception is the sidebar category disclosure (`SidebarGroup`): its links reveal with a 200ms `grid-template-rows` and opacity transition on the `ease-out-strong` token (`cubic-bezier(0.23, 1, 0.32, 1)`), its chevron rotates with the same timing on a line carrying the `interface-style: allowed` escape, and `motion-reduce:transition-none` removes all of it. Do not add other easing tokens for spatial animation.

Navigation preloads on intent: the router runs with `defaultPreload: "intent"`, so hovering or focusing a link loads the destination route's code before the click.

## Allowed primitives

- **`PageHeader`:** opens every screen with one title and right-aligned actions. It takes no description, and neither do `SettingsGroup` and `AdminPlaceholder`, so the type check rejects a new one.
- **`FormSheet`:** a create or edit form named by its title. Pass `target` when the form acts on an existing record or selection (`data-1`, `3 servers`); never write a sentence there.
- **`Surface`:** the single bordered region for a panel, form, or table; never nest one `Surface` inside another.
- **`SettingsGroup` / `SettingsRow`:** grouped settings rows with `divide-y` separators; use for settings and configuration screens. A row `description` states a unit, a limit, or an effect the label does not ("zero disables the throttle"); delete it when hiding it loses nothing. Rows that repeat the same fields share one set of column headings instead.
- **`EmptyState`:** inert empty and placeholder surfaces; an empty state exposes no controls beyond an explicit action, and never repeats an action already shown in the heading above it.
- **`StatCard`:** summary metric card; the tone colors only the value text and the 16px icon shown inline beside the label, with no icon tile. A hint appears only when it adds information (count hints read "N total"); never restate the label.
- **`Badge`:** compact status label (`rounded-sm border px-1.5 text-xs`); use the semantic variants (`success`, `warning`, `info`, `destructive`) for status and `outline`/`secondary` for neutral metadata. Never use filled pills.
- **Page-level tabs:** never import `@/components/ui/tabs` or render `<Tabs` in a screen; use routes, stacked sections, or `aria-pressed` segmented buttons instead.
- **`MultiValueInput`:** the only multi-value field: removable chips in one bordered input with optional filtered suggestions and free-form entry; never ask for comma-separated text or build a separate checkbox dropdown.
- **`ResourceTable` header:** Search, Advanced search, and Columns are one `ButtonGroup` of icon-only `icon-sm` buttons with tooltips and matching accessible names; screen `actions` render as a second `ButtonGroup` with icon and label. The table renders at most one primary action (an explicit `variant: "default"`, else the first action labelled New, Add, or Create). Tables carry no description; a table that is the only content under a `PageHeader` passes `hideTitle`, and a hidden-title placeholder table renders no header. The pagination footer hides when a finished request reports zero rows.
- **`Tooltip`:** `components/ui/tooltip.tsx`, opacity-only motion; use it to name icon-only controls.

## Forbidden utilities

The style guard rejects these in application source unless the line carries an explicit escape comment (`// interface-style: allowed — <reason>` in TS/TSX, `/* interface-style: allowed — <reason> */` in CSS). In CSS, the guard checks at-rule parameters (`@apply`, `@utility`, `@source inline`, and other at-rules) and selectors; comments and declarations are not scanned:

- `backdrop-blur*` and translucent shell chrome (`bg-background/95`, etc.); shells stay opaque.
- `bg-gradient*`, `bg-clip-text`, and `text-transparent`.
- `rounded-xl`, `rounded-2xl`, `rounded-3xl`, and `rounded-4xl` (including directional variants such as `rounded-t-xl`).
- `shadow-*` outside floating overlays; prefer borders over shadows. When a floating overlay needs separation, escape that line with a reason.
- Tinted semantic backgrounds such as `bg-success/5` or `bg-destructive/10`; use `text-*` and `border-*/40` for status.
- `zoom-in*`, `zoom-out*`, `slide-in-from-*`, `slide-out-to-*`, `transition-transform`, `active:scale-*`, and `ease-drawer`; motion stays color and opacity only.

## Shared component guard

The shared component guard rejects hand-rolled copies of the building blocks below. A legitimate exception carries `// shared-components: allowed — <reason>` on the line or directly above it.

- **Confirmation dialogs:** use `ConfirmDialog` (`frontend/src/components/interface/confirm-dialog.tsx`) for destructive and release/remove confirmations; raw `<AlertDialog` stays in the two-factor dialogs that need a code field or media icon.
- **Data-grid columns:** build columns with `tableColumns` / `tableColumn` (`frontend/src/features/admin/columns.tsx`); screens never render `DataGridColumnHeader` directly. A column with a custom header stays a raw `ColumnDef` beside the `tableColumns` call.
- **Client-side paging:** use `clientPage` (`frontend/src/features/admin/query.ts`) for arrays already loaded in memory; never copy a local page slicer.
- **Password fields:** use `PasswordInput` (`frontend/src/components/auth/password-input.tsx`) for the show/hide toggle.
- **Form fields:** use `Field` (`frontend/src/features/admin/kit.tsx`) for one label and one control, including selects and textareas passed as its child.
- **Feedback lines:** use `ErrorAlert` / `ErrorText` and `LoadingText` (`frontend/src/components/interface/primitives.tsx`) instead of raw alert and loading paragraphs.
- **Settings cards:** use `SettingsCard` for the account and organization cards, and `SettingsGroup` (with `error` and `surfaceClassName` when needed) for grouped settings rows.
- **Status labels:** use `StatusBadge` with the tone helpers in `frontend/src/components/ui/badge.tsx`; raw `<Badge variant={…}>` with a computed variant is rejected.
- **Query errors:** wrap fetcher failures through `useQueryData` or `useList` (`frontend/src/features/admin/kit.tsx`); no local `try/catch` with `toApiError` inside a `queryFn`.
- **Create/edit sheets:** use `useDraftSheet` (`frontend/src/features/admin/use-draft-sheet.ts`) for the open state and draft value, so closing resets the draft.

## Component duplication guard

`leaf/component-duplication` runs in `bun run lint`. It visits every application `.tsx` file and rejects the same non-trivial JSX block (four or more elements) appearing in two or more places, in one file or across files. Repeated markup is a component waiting to be extracted.

- The signature keeps tag names, attribute names, normalized `className` tokens, and child structure. Text children and expression contents become placeholders, so copies with different data still match; other string attribute values normalize to `"str"`.
- Repeated blocks rooted at a shared primitive (`Field`, `FormSheet`, `SettingsRow`, `SettingsGroup`, `SettingsCard`, `DialogHeader`, `DialogFooter`, `SheetHeader`, `SheetFooter`, `CardHeader`, `CardFooter`, `AlertDialogHeader`, `AlertDialogFooter`, `Select`, `SelectContent`, `PageHeader`, `AdminPageHeader`, `ResourceTable`, `ConfirmDialog`) are ordinary composition and ignored.
- Only the outermost repeated block is reported when a nested block repeats too.
- A legitimate exception carries `// component-duplication: allowed — <reason>` on the line of the JSX opening tag or directly above it.
- Extract a local component when the copy stays in one file; promote it to a shared module when a second file needs it.

## Server paging guard

`leaf/server-paging` runs in `bun run lint` and rejects every `fetchAllPages(` and `clientPage(` call outside `frontend/src/features/admin/query.ts`. A single-endpoint list calls `fetchPage` against its resource endpoint so the server applies page, search, and structured filters. A legitimate exception carries `// server-paging: allowed — <reason>` on the call line or in the first three lines of the file when the whole module merges endpoints or renders an inline array from one document.

- **Server-paged lists:** every administration and server list backed by one resource endpoint uses `fetchPage` with the endpoint's own `page`, `per_page`, `search`, and `filter` parameters, and renders the total from the response metadata.
- **Fetch-all exceptions:** `fetchAllPages` is allowed only for option lists that are not paged (nodes, node groups, eggs, task types) and for merged views that need every source row; the escape comment names the reason.
- **Client-paging exceptions:** `clientPage` is allowed only for merged multi-endpoint views (unified Storages, unified Backups, server Volumes & Disks, server Access Control, server Schedules) and inline arrays returned inside one document (tasks, firewall rules, startup variables, directory entries, health checks); the escape comment names the reason.
- **Never fetch all to page:** a new single-endpoint list that fetches every page and slices in the browser is a defect; add the endpoint query parameters instead.

## Composition rules

- One bordered surface per region: do not nest cards inside cards or wrap a `Surface` in another bordered container.
- Color only for status and key values; neutral surfaces stay neutral, and branding accent appears only on primary actions and selection.
- No page-level tabs: use routes or a single stacked page with sections; inline segmented controls use `aria-pressed` buttons.
- **Console page:** one details strip shows name, status, and address, plus CPU, memory, and disk while the server runs; the console header never repeats the name or status.
- **Unbuilt sections:** a section joins `ADMIN_SECTIONS` only when its screen works. A reserved route renders `AdminPlaceholder` or an inert table and has no navigation entry.
- **Console header:** the VM console header centers its VNC/Serial Select, aligns the active mode's action `ButtonGroup` to the right side, and gives every button a visible label; the header Reconnect button is hidden while VNC is connected, and automatic VNC reconnect disables both reconnect buttons until its 10-retry budget is exhausted.
- Shells are opaque (`bg-background`, `bg-sidebar`) with sticky headers and a border; never blur the header or sidebar. The administration shell has no top bar: the page header is the first element of the content.
- **Narrow navigation:** below `md` the sidebar navigation is one row that scrolls sideways; an open category shows its links inline after its button and a closed one takes no space.
- **Files tools:** the server Files page offers search, create directory, copy, pull URL, compress, decompress, and signed URL from a More menu in the files table toolbar, never as a settings-row section; Clear results sits beside the results it clears.
- Copy is short and literal: one title per screen, no filler descriptions, no duplicated labels; keep field labels and helper text that explain behavior.
- **IPv6 subnet sheet:** the subnet mode uses the shared `SelectInput`, allocated addresses and router prefixes render read-only in the sheet's table, and router or mixed subnets offer a server select and a neutral Grant prefix action.
- **Admin server row actions:** Remove and Force delete live in the shared `…` row-action menu and open the shared `ConfirmDialog`; destructive copy names the effect (remove vs. force delete including node-side cleanup), and Force delete surfaces a non-empty node error as a warning toast.
- **Server failure reasons:** a server whose creation or provisioning failed renders its API `error_reason` as small destructive status text directly under the status indicator — under the badge in the server list's Status column and below the name and status in the server-scoped sidebar — so a failure explains itself without a trip to the Activity Log.
- **Operating Systems:** Local templates and ISOs stack as shared `ResourceTable` sections without tabs; Local templates show distribution, release, variant, architecture, format, kind, media group, and status with Delete row actions and OS artwork in the Name column. Add local template opens a wizard sheet with Incus Image and URL choices; Incus Image opens a shadcn Dialog popup with a placement node selector, search, and the available distros and images for the selected node, selecting one closes the popup and auto-fills the template metadata, the sheet keeps only the selected image summary, name, `download_mode` download behavior, and media group with an Advanced settings accordion for manual metadata, and URL mode shows the URL field with manual metadata in the accordion. Incus images default to `dynamic` (Pull dynamically) and URL mode defaults to `all_nodes` (download to all nodes); catalog and placement errors show in the popup or sheet. Media groups open in a dialog and control visibility only with no artwork field.

## Review checklist

- Run `bun run lint` and fix every `leaf/interface-style` violation instead of adding escapes.
- When `leaf/component-duplication` reports a repeated JSX block, extract the component instead of adding an escape.
- Check every new screen composes `PageHeader` and `Surface`/`SettingsGroup` instead of hand-built cards.
- Check status colors appear only on text, compact badges, dots, or metric values.
- Check there are no nested bordered surfaces and no page-level tabs.
- Hide each helper text mentally: when the task stays clear, delete it.
- Check table headers: icon-only controls, at most one primary action, no description, and `hideTitle` when the table is a screen's only content under its `PageHeader`.
- Check motion stays color and opacity only: no slide, zoom, scale, or transform transition classes.
- Check every new list calls `fetchPage` against its endpoint; any `fetchAllPages` or `clientPage` exception carries a `server-paging: allowed` reason.
- Check tables render the shared "This table has no data." empty message instead of per-screen empty copy.
- Check light and dark modes in a browser at desktop and narrow widths; the header and sidebar must be opaque with readable contrast.
- Check admin VMs Remove and Force delete row actions are permission-gated, use the shared row-action menu and `ConfirmDialog`, and Force delete surfaces a node error.
- Check the Operating Systems screen stacks Local templates and ISOs as shared `ResourceTable` sections with no Distributions or Incus images tables, and the Add local template wizard opens the Incus Image picker popup with node selector, search, and distro/image list, keeps an Advanced settings accordion for manual metadata, defaults download behavior per source, and shows catalog and placement errors in the popup or sheet.
