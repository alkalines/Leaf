# Design

## Context

See `proposal.md` for motivation. Current state that shapes the approach:

- `frontend/src/index.css` carries the default shadcn neutral oklch palette, `--radius: 0.625rem`, and a separate `--sidebar` surface. Components mix `rounded-xl` (cards, stat cards, empty state), `rounded-lg` (buttons), `rounded-md` (nav items), and `rounded-4xl` (badges).
- `frontend/src/components/interface/primitives.tsx` renders `rounded-xl` surfaces, `StatCard` with tinted backgrounds (`bg-success/5`, `border-success/35`) and solid semantic icon chips, and an `EmptyState` with a boxed icon.
- Both shells use `bg-background/95 backdrop-blur` on the sticky header; the admin shell adds an uppercase "Admin" pill.
- `components/ui/*` are copied shadcn components with `shadow-md`/`shadow-lg` popovers and slide/zoom animations from `tw-animate-css`.
- `lib/branding.tsx` writes `--primary`, `--primary-foreground`, `--accent`, and `--accent-foreground` onto `:root` from installation branding, so those tokens are owned by branding and must stay the only accent colors.
- Behavior is pinned by `openspec/specs/interface/spec.md`, `openspec/specs/themes/spec.md`, and component tests under `frontend/src/features/`.

## Goals / Non-Goals

**Goals:**
- One visual base owned by `index.css` tokens and the shared primitives, inherited by every screen.
- Flat, neutral, compact, typographic presentation; color only for status and key values.
- Fine-tuning happens on tokens (palette, radius, density) without touching screens.
- Keep every functional behavior and existing test expectation about structure, roles, and copy meaning.

**Non-Goals:**
- Changing navigation, routes, permissions, or shells' information architecture.
- Replacing shadcn, ReUI data grid, or the theme/branding providers.
- Adding a webfont, icon set, or any dependency.
- Backend or API changes.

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

Sweep screen titles, descriptions, and empty states to remove filler and duplicated labels; keep field labels and helper text that explain behavior. No change to routes, form fields, or actions.

- **Why:** the spec makes copy part of the visual language; short text is most of what makes a panel feel calm.

### 6. Verification is behavior-first

- Existing component tests (`bun run test`) must stay green; update only assertions that pinned the old visual structure (e.g., tinted stat card expectations) with the new neutral behavior.
- `bun run lint` and `just verify` gate the change.
- Visual check in a browser at desktop and narrow widths in light and dark, covering dashboard, servers, settings, and the admin shell.
- Because styling is not unit-testable, the guard against drift is the token + primitive ownership rule in the agent design contract (Decision 7), enforced by a lint check.

### 7. Agent-facing design contract in `docs/agents/interface-design.md`, enforced by lint

Other agents must be able to follow the language without reading this change. The contract is a normative, short document that stays after archive:

- Token roles: neutral surface tokens (`background`, `card`, `sidebar`, `border`, `muted`), branding-owned `primary` and `accent`, and semantic tokens allowed only on status and key values.
- Allowed primitives and when to use each (`PageHeader`, `Surface`, `SettingsGroup`/`SettingsRow`, `EmptyState`, `StatCard`, `Badge` status labels).
- Forbidden utilities: `backdrop-blur*`, `bg-gradient*`, `rounded-xl`/`rounded-2xl`/`rounded-3xl`/`rounded-4xl` in app components, `shadow-*` outside floating overlays, tinted semantic backgrounds such as `bg-success/5`, and `bg-clip-text`/`text-transparent`.
- Composition rules: one bordered surface per region (no nested cards), color only for status and key values, no page-level tabs, copy rules from the concise-copy requirement.
- Review checklist an agent runs before finishing a screen.

`AGENTS.md` names the minimal visual language as mandatory in Conventions and adds the document to Read before, so every agent loads it before touching a screen. The forbidden-utility list is enforced by `frontend/scripts/check-interface-style.ts` (run by `bun run lint`, hence `just lint` and `just verify`), with an explicit per-line escape comment (`// interface-style: allowed — reason`) for legitimate exceptions such as floating overlays. This is a lint check, not a unit test: scanning source text is lint's job, and the OpenSpec spec stays behavior-only per the repository rules.

- **Why:** prose rules drift and `design.md` is archived with the change; a normative doc plus a machine check is what makes other agents strictly follow the language.
- **Alternative rejected:** putting the rules in `openspec/specs/interface/spec.md`. Implementation choices belong in agent docs and design, never in a behavior spec.

## Risks / Trade-offs

- [Re-adding shadcn components overwrites `components/ui` restyles] → Keep the styling in tokens where possible, and note in `docs/agents/interface.md` that `components/ui` is customized.
- [Branding colors can break the neutral calm] → Accent applies only to primary actions and selection; verify contrast with light/dark and a saturated brand color.
- [Removing tinted stat cards reduces at-a-glance scanning] → Keep semantic color on the value and a small status icon; revisit if the user wants stronger emphasis.
- [ReUI data grid carries its own shadows and radii] → Map its CSS variables to the tokens; do not fork its source.
- [Lint guard flags a legitimate utility] → The per-line escape comment requires a reason; keep the forbidden list narrow (only the decorative utilities the language bans) and never widen it to catch-all classes.

## Open Questions

- Exact radius (`0.25rem` vs `0.375rem`) and density are tuning knobs; the user will fine-tune during implementation without changing specs or tasks.
