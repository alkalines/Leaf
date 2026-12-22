# Tasks

## 1. Contrast

- [x] 1.1 Write red tests for readable brand shades per theme and for success tones on audit outcomes and active states, then compute the shades in `lib/branding.tsx`, map them in `index.css`, and change the badge tones.

## 2. Copy

- [x] 2.1 Write red tests that a form sheet names its target and that Limits & Security shows one set of rate limit headings.
- [x] 2.2 Remove `description` from `PageHeader`, `AdminPageHeader`, `SettingsGroup`, and `AdminPlaceholder`, replace it with `target` on `FormSheet`, and update every screen; `tsc` proves no caller remains.
- [x] 2.3 Remove settings row, dialog, and card descriptions that restate their label, and render the rate limits under shared headings.

## 3. Tables, console, and navigation

- [x] 3.1 Write a red test that an empty table hides its footer, then hide it in `ResourceTable`.
- [x] 3.2 Write red Console tests for the strip with and without live readings and for a name shown once, then rebuild the strip and the console header.
- [x] 3.3 Write a red navigation test for the ten unbuilt sections, then remove them from the section and category lists and update the parity E2E list.

## 4. Nested boxes and repeats

- [x] 4.1 Write red tests for one Create organization action, collapsed node addresses, and the log panel, then fix those screens and flatten the SFTP card and the Notifications placeholder.

## 5. Docs and verification

- [x] 5.1 Update `docs/agents/interface-design.md` and `docs/agents/interface.md`.
- [x] 5.2 Run `bun run lint`, `bun run format:check`, `bun run test`, `bun run build`, and `openspec validate --all --strict`, and check the changed screens in the browser in both themes.
- [ ] 5.3 Run `just verify`. (Not run: its `e2e` step drops and recreates the dev `leaf` database and regenerates `data/pki`, which needs the user's authorization. The updated parity E2E list is therefore unexecuted.)
