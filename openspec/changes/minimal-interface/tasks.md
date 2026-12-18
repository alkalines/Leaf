# Tasks

## 1. Tokens

- [ ] 1.1 Redefine the neutral palette, flat surface aliases (`--card`, `--sidebar`), single radius scale, and border values in `frontend/src/index.css`; verify `bun run build` succeeds and branding overrides still apply.
- [ ] 1.2 Confirm semantic tokens are used only for status and key values by scanning `frontend/src` for tinted backgrounds and filled status chips; record the list of call sites to update.

## 2. Shared primitives

- [ ] 2.1 Restyle `PageHeader`, `Surface`, `SettingsGroup`, `SettingsRow`, and `EmptyState` in `frontend/src/components/interface/primitives.tsx` to the flat neutral style; verify existing primitive consumers render and `bun run test` passes.
- [ ] 2.2 Restyle `StatCard` so the card stays neutral and tone applies to the value and status detail; update any test asserting the old tinted card and verify the dashboard test passes.

## 3. Shells

- [ ] 3.1 Make the `AppShell` and `AdminShell` headers and sidebars opaque and flat, remove the admin badge pill, and keep sticky behavior and borders; verify `frontend/src/features/interface/shell.test.tsx` passes.
- [ ] 3.2 Check the normal and admin shells at desktop and narrow widths in light and dark; verify no translucent or blurred chrome remains.

## 4. Base components

- [ ] 4.1 Align `button`, `badge`, `card`, `input`, `textarea`, and `label` with the token radius, border, and status-label style; verify `bun run lint` and `bun run test` pass.
- [ ] 4.2 Align `dialog`, `alert-dialog`, `dropdown-menu`, `select`, `popover`, and `tabs` to flat bordered surfaces with opacity-only motion; verify overlay tests and manual open/close in a browser pass.
- [ ] 4.3 Map the ReUI data grid surface and border variables to the neutral tokens without editing its internals; verify admin list screens render with flat surfaces.

## 5. Screen sweep and copy

- [ ] 5.1 Apply the primitives and remove one-off decorative styles across dashboard, servers, settings, organization, auth, and admin screens; verify each screen's existing component tests pass.
- [ ] 5.2 Tighten titles, descriptions, and empty-state copy on the swept screens per the concise copy requirement; verify no filler or duplicated labels remain.
- [ ] 5.3 Update `docs/agents/interface.md` to point at the design contract and note that `components/ui` is customized and ReUI variables map to the neutral tokens.

## 6. Design contract and enforcement

- [ ] 6.1 Write `docs/agents/interface-design.md` with the token roles, allowed primitives, forbidden utilities, composition rules, and review checklist; verify every rule matches the implemented base.
- [ ] 6.2 Add `frontend/scripts/check-interface-style.ts` rejecting the forbidden utilities with a per-line `// interface-style: allowed — <reason>` escape, wire it into the frontend `lint` script, and verify `bun run lint` fails on a seeded violation and passes after reverting it.
- [ ] 6.3 Update `AGENTS.md` Conventions and Read before to make the minimal visual language and `docs/agents/interface-design.md` mandatory for interface work; verify the references resolve.

## 7. Verification

- [ ] 7.1 Run `just verify` and confirm it is green.
- [ ] 7.2 Review the dashboard, servers, settings, and admin screens in a browser in light and dark at desktop and narrow widths; verify flat surfaces, single accent, opaque chrome, and readable contrast.
