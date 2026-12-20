# Tasks

## 1. Incus rebuild and root password

- [ ] 1.1 Update `backend/crates/node/provider-incus/tests/capabilities.rs` with red tests that a stopped VM rebuild force-stops when running, rebuilds with a resolved remote image source, starts the instance, and execs `chpasswd` with stdin; replace the stopped-VM refusal test; run the focused provider test and confirm the red failure (or report the command blocked when Docker is unreachable).
- [ ] 1.2 Move the image source resolution into `api.rs`, make `IncusProvider::rebuild` stop/rebuild/start and apply the password for VMs, and fix `set_root_password` to pipe the entry to `chpasswd`; run the focused provider tests and confirm they pass (or report blocked).

## 2. Operating system page

- [x] 2.1 Write red frontend tests for the Operating system sidebar link, route guard, current OS and reinstall count, reinstall confirmation sending the template name and root password, root password change sending the new password, disabled password action on a stopped VM, and wrong-kind redirect; run the focused test file and confirm they fail for the missing page.
- [x] 2.2 Implement `frontend/src/features/servers/detail/os.tsx`, the `/servers/$serverId/os` route, and the VM sidebar link; regenerate the route tree through Vite and run the focused tests until green.

## 3. VM creation asks for an operating system

- [x] 3.1 Update the VM creation tests to expect a required Operating system field, disabled Create until chosen, and a request with `template_id` and no `image`; run the focused tests and confirm they fail before the dialog change.
- [x] 3.2 Change the VM creation dialog to label Template as Operating system, require a selection, and stop sending the hardcoded image; update the remaining creation tests and run them until green.

## 4. Documentation and verification

- [x] 4.1 Update `docs/agents/frontend.md` and `docs/agents/node.md` for the Operating system page, creation dialog, and Incus rebuild sequence; run `bun run lint`, `bun run format:check`, and the affected frontend test files, then `openspec validate --all --strict`; report `just verify` as blocked if Docker is unreachable.

## Workflow follow-up

- Archive the change after review and `openspec validate --all --strict`.
