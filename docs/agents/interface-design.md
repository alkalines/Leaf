# Interface design

The shared visual language for every Leaf screen: neutral flat surfaces, one radius scale, and color reserved for status and key values. `frontend/scripts/check-interface-style.ts` enforces the forbidden-utility list through `bun run lint`.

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

The style guard rejects these in application source unless the line carries an explicit escape comment (`// interface-style: allowed — <reason>`):

- `backdrop-blur*` and translucent shell chrome (`bg-background/95`, etc.); shells stay opaque.
- `bg-gradient*`, `bg-clip-text`, and `text-transparent`.
- `rounded-xl`, `rounded-2xl`, `rounded-3xl`, and `rounded-4xl` (including directional variants such as `rounded-t-xl`).
- `shadow-*` outside floating overlays; prefer borders over shadows. When a floating overlay needs separation, escape that line with a reason.
- Tinted semantic backgrounds such as `bg-success/5` or `bg-destructive/10`; use `text-*` and `border-*/40` for status.

## Composition rules

- One bordered surface per region: do not nest cards inside cards or wrap a `Surface` in another bordered container.
- Color only for status and key values; neutral surfaces stay neutral, and branding accent appears only on primary actions and selection.
- No page-level tabs: use routes or a single stacked page with sections; inline segmented controls use `aria-pressed` buttons.
- Shells are opaque (`bg-background`, `bg-sidebar`) with sticky headers and a border; never blur the header or sidebar.
- Copy is short and literal: one title per screen, no filler descriptions, no duplicated labels; keep field labels and helper text that explain behavior.

## Review checklist

- Run `bun run lint` and fix every `check-interface-style.ts` violation instead of adding escapes.
- Check every new screen composes `PageHeader` and `Surface`/`SettingsGroup` instead of hand-built cards.
- Check status colors appear only on text, compact badges, dots, or metric values.
- Check there are no nested bordered surfaces and no page-level tabs.
- Check light and dark modes in a browser at desktop and narrow widths; the header and sidebar must be opaque with readable contrast.
