# Interface design

The shared visual language for every Leaf screen: neutral flat surfaces, one radius scale, and color reserved for status and key values. The Leaf Oxlint plugin in `frontend/scripts/oxlint-plugin-leaf.ts` exposes `leaf/interface-style` for the forbidden-utility list in TS/TSX, `leaf/shared-components` for the shared building blocks, and `leaf/component-duplication` for repeated JSX blocks, all through `bun run lint`. `frontend/scripts/check-interface-style-css.ts` applies the same `leaf/interface-style` rule list to CSS through PostCSS, sharing the patterns from `frontend/scripts/interface-style-rules.ts`.

## Token roles

- **Neutral surfaces:** `background`, `card`, `sidebar`, `border`, and `muted` live in `frontend/src/index.css`. `card` and `sidebar` alias `background`, so regions separate with borders rather than shadows or tints.
- **Branding-owned color:** `primary` and `accent` are written at runtime by `lib/branding.tsx` from installation branding. Use them for primary actions and selection only; never hardcode accent colors in screens.
- **Semantic color:** `success`, `warning`, `info`, and `destructive` keep their hue and are allowed only on status text, status dots, compact status badges, and metric values. They never fill card or row backgrounds.
- **Radius:** `--radius` is `0.375rem`; surfaces and controls use `rounded-md`, small elements use `rounded-sm`. Do not use `rounded-xl` or larger in application components.
- **Type scale:** page title `text-xl font-semibold tracking-tight`, section title `text-sm font-medium`, body `text-sm`, meta `text-xs text-muted-foreground`.

## Allowed primitives

- **`PageHeader`:** opens every screen with one title, an optional description, and right-aligned actions.
- **`Surface`:** the single bordered region for a panel, form, or table; never nest one `Surface` inside another.
- **`SettingsGroup` / `SettingsRow`:** grouped settings rows with `divide-y` separators; use for settings and configuration screens.
- **`EmptyState`:** inert empty and placeholder surfaces; an empty state exposes no controls beyond an explicit action.
- **`StatCard`:** summary metric card; the tone colors only the value text and the small icon.
- **`Badge`:** compact status label (`rounded-sm border px-1.5 text-xs`); use the semantic variants (`success`, `warning`, `info`, `destructive`) for status and `outline`/`secondary` for neutral metadata. Never use filled pills.
- **`MultiValueInput`:** the only multi-value field: removable chips in one bordered input with optional filtered suggestions and free-form entry; never ask for comma-separated text or build a separate checkbox dropdown.

## Forbidden utilities

The style guard rejects these in application source unless the line carries an explicit escape comment (`// interface-style: allowed — <reason>` in TS/TSX, `/* interface-style: allowed — <reason> */` in CSS). In CSS, the guard checks at-rule parameters (`@apply`, `@utility`, `@source inline`, and other at-rules) and selectors; comments and declarations are not scanned:

- `backdrop-blur*` and translucent shell chrome (`bg-background/95`, etc.); shells stay opaque.
- `bg-gradient*`, `bg-clip-text`, and `text-transparent`.
- `rounded-xl`, `rounded-2xl`, `rounded-3xl`, and `rounded-4xl` (including directional variants such as `rounded-t-xl`).
- `shadow-*` outside floating overlays; prefer borders over shadows. When a floating overlay needs separation, escape that line with a reason.
- Tinted semantic backgrounds such as `bg-success/5` or `bg-destructive/10`; use `text-*` and `border-*/40` for status.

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

## Composition rules

- One bordered surface per region: do not nest cards inside cards or wrap a `Surface` in another bordered container.
- Color only for status and key values; neutral surfaces stay neutral, and branding accent appears only on primary actions and selection.
- No page-level tabs: use routes or a single stacked page with sections; inline segmented controls use `aria-pressed` buttons.
- Shells are opaque (`bg-background`, `bg-sidebar`) with sticky headers and a border; never blur the header or sidebar.
- Copy is short and literal: one title per screen, no filler descriptions, no duplicated labels; keep field labels and helper text that explain behavior.

## Review checklist

- Run `bun run lint` and fix every `leaf/interface-style` violation instead of adding escapes.
- When `leaf/component-duplication` reports a repeated JSX block, extract the component instead of adding an escape.
- Check every new screen composes `PageHeader` and `Surface`/`SettingsGroup` instead of hand-built cards.
- Check status colors appear only on text, compact badges, dots, or metric values.
- Check there are no nested bordered surfaces and no page-level tabs.
- Check light and dark modes in a browser at desktop and narrow widths; the header and sidebar must be opaque with readable contrast.
