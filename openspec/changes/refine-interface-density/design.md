## Context

A screenshot pass over all 51 screens and their dialogs, menus, and empty states showed the same sources of clutter on most of them: table headers that repeat the page header, a four-button labeled toolbar on every table, an administration top bar that only says "Administration", summary cards with boxed icons and hints that restate the label, and the server Files page listing eight tools as settings rows. The user approved five cleanups and declined others (lighter attribution footer, compact console summary strip, hiding pagination on single-page tables, removing the blurred placeholder tables), so those stay as they are.

## Goals / Non-Goals

**Goals:**
- Remove repeated titles and descriptions between page headers and tables.
- Make the table toolbar read as one quiet control group plus the screen's actions.
- Drop chrome that carries no information (administration top bar, boxed stat icons, restating hints).
- Fold the Files tools into the files table toolbar.

**Non-Goals:**
- Pagination footer behavior, the attribution footer, the console page layout, and to-be-constructed placeholders.
- Any backend, API, or data change.
- Branding color handling (the default primary color is dark navy, which reads dim on the dark theme; that is the installation's branding and out of scope here).

## Decisions

### Icon-only toolbar controls with tooltips
Search, Advanced search, and Columns render as `icon-sm` outline buttons inside one `ButtonGroup`, each with `aria-label` and a tooltip carrying the same name. Keeping the accessible names identical keeps the existing behavior and tests (`getByRole("button", { name: "Advanced search" })`) valid. The shadcn `Tooltip` primitive is added to `components/ui` for this, using opacity-only motion to satisfy the interface-style guard.

### Screen actions in their own group
Screen actions render as a second `ButtonGroup` beside the controls, keeping icon and label. Mixing icon-only controls and labeled actions in one group read as a single bar of unequal buttons.

### One primary action per table, chosen by the table
`ResourceTable` picks the primary action itself: an action with an explicit `variant: "default"` wins (the firewall Save action); otherwise the first action whose label starts with New, Add, or Create becomes primary. Every other action renders as outline even if it asks for `default`. Alternatives considered: marking create actions at each of the ~45 call sites, which needs a lint guard to keep new screens consistent. Choosing in the component enforces the rule in one place for every table with no guard, and the repository is English-only, so label-based detection does not fight translation.

### Descriptions removed from the table type
`ResourceTable` loses its `description` prop, so TypeScript rejects any new table description; no lint guard is needed. A new `hideTitle` prop renders the title as a screen-reader-only `h2`, used on screens where a single table is the only content under a `PageHeader`; a placeholder table with a hidden title renders no header at all. Tables on multi-table pages and on server pages without a page header keep their visible title.

### No administration top bar
The `AdminShell` header bar is removed; the page header is the first element of the content. The sidebar already names the area (brand link plus the Admin label).

### Summary cards
`StatCard` renders its icon at 16px inline before the label with the tone color, without the muted tile. Restating hints ("Servers reporting errors", "Servers powered off") are removed at the call sites; count hints read "N total", so the dashboard Notifications hint changes from "N notices" to "N total". The administration Notifications card moves from the `accent` tone to `neutral`, because `text-primary` with the default navy branding was unreadable on the dark theme.

### Egg catalog source link
The Egg catalog description used to be the only place showing the catalog repository URL. The URL now renders as a muted link in the catalog table header (through `headerActions`), so the source stays visible without a description line.

### Files tools menu
The File tools settings group is replaced by a More dropdown passed through `ResourceTable.headerActions`, with items gated by the same `file.create` and `file.archive` checks. Clear results moves next to the search results table and the signed URL, the only places it has an effect.

## Risks / Trade-offs

- Icon-only controls are less discoverable than labeled buttons → tooltips and unchanged accessible names; the icons are the standard search, sliders, and columns glyphs.
- Label-based primary detection could pick an unintended action if a future label starts with New/Add/Create but is not a create action → documented in the design contract; an explicit `variant: "default"` overrides it.
- Hidden titles rely on screen authors choosing `hideTitle` → documented in the design contract and review checklist.
