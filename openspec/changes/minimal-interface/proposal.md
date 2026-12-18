# Proposal

## Why

The panel works, but its interface reads as generic template UI: default shadcn styling, translucent blurred headers, tinted metric cards with colored icon chips, pill badges, oversized and mixed corner radii, and verbose copy. It is noisy to scan and does not look like a deliberate hosting panel. This change establishes a minimal, flat, typographic visual base that every screen inherits, so later work builds on one consistent language instead of one-off styles.

## What Changes

- **Visual language:** neutral grayscale surfaces separated by 1px borders, one brand accent reserved for primary actions and selection, semantic color (`success`, `warning`, `info`, `destructive`) reserved for status indicators and key values, opaque chrome, and one radius and type scale.
- **Shared primitives:** restyle `PageHeader`, `Surface`, `SettingsGroup`, `SettingsRow`, `EmptyState`, and `StatCard` to a compact, flat, bordered style. Metric cards stay neutral and carry tone only on the value and status detail.
- **Shells:** flat opaque sidebar and header on the same neutral surface as the page, separated by borders; remove translucent blur and the admin badge pill.
- **Base components:** bring the shared `components/ui` components (button, badge, card, input, select, dialog, dropdown, table, tabs, empty) onto the same tokens. Badges become compact status labels instead of filled pills.
- **Motion and copy:** keep brief opacity/color feedback only; remove decorative slide and zoom animations. Tighten copy so labels name the thing and descriptions state what the control does, with no marketing prose.
- **Design contract for agents:** add a normative `docs/agents/interface-design.md` (token roles, allowed primitives, forbidden utilities, composition rules, review checklist), reference it from `AGENTS.md`, and enforce the forbidden-utility list with a lint guard wired into `just lint` so future agents cannot drift back to the old styling.
- **Out of scope:** navigation structure, routes, permissions, API, generated client, and any functional behavior defined by existing specs.

## Capabilities

### Modified Capabilities
- `interface`: adds the minimal visual language and concise copy requirements, and updates the shared interface primitives requirement to a flat neutral style.

## Impact

`frontend/src/index.css`, `frontend/src/components/interface/*`, `frontend/src/components/ui/*`, screens under `frontend/src/routes` and `frontend/src/components/{admin,auth,settings,organization}`, `docs/agents/interface.md`, `docs/agents/interface-design.md`, `AGENTS.md`, `frontend/package.json`, the new interface-style lint guard, and the frontend component tests that assert on the affected primitives. No backend, API, or generated client changes.
