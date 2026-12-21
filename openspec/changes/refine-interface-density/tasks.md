# Tasks

## 1. Table header and toolbar

- [x] 1.1 Write red `ResourceTable` tests: Search, Advanced search, and Columns are icon-only buttons with those accessible names; header actions render in their own group; the first New/Add/Create action is primary and others are outline; an explicit `default` variant wins and only one primary renders; `hideTitle` keeps the title as an accessible heading without visible text.
- [x] 1.2 Add the shadcn `Tooltip` primitive with opacity-only motion and rebuild the `ResourceTable` header: icon control group with tooltips, separate action group, primary selection, `hideTitle`, and no `description` prop; verify the tests pass.
- [x] 1.3 Remove every table description, set `hideTitle` on single-table screens under a `PageHeader`, and update the screen tests that read table descriptions.

## 2. Shell and summary cards

- [x] 2.1 Write a red shell test that no Administration bar renders above administration content, then remove the `AdminShell` top bar.
- [x] 2.2 Write red tests for the compact summary cards (no restating hints on the dashboard, neutral Notifications card), then render `StatCard` icons inline without a tile and update the call sites.

## 3. Files tools

- [x] 3.1 Write red Files tests: the More menu lists the tools by permission, choosing one opens its sheet, no File tools section renders, and Clear results appears beside results; then move the tools into the files table toolbar.

## 4. Docs and verification

- [x] 4.1 Update `docs/agents/interface-design.md` and `docs/agents/interface.md` with the toolbar, primary action, table title, and summary card rules.
- [ ] 4.2 Run `bun run lint`, `bun run test`, `bun run build`, `openspec validate --all --strict`, and `just verify`; recapture the screens and compare them with the baseline screenshots. (Frontend checks, spec validation, and the screen recapture are green; `just verify` is not run: its `e2e` step drops and recreates the dev `leaf` database and regenerates `data/pki`, and its backend steps need the Docker toolchain this Windows shell cannot reach.)
