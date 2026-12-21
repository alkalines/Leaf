# Tasks

## 1. Node media cleanup on delete

- [x] 1.1 Red: provider-incus test deletes a template by its alias and deletes nothing for an unknown name; app-media tests assert template and ISO deletion call the node gateway
- [x] 1.2 provider-incus resolves a template id against fingerprints and aliases before deleting the image
- [x] 1.3 app-media deletes the node media for templates and ISOs after removing the record, ignoring unreachable nodes and providers without media

## 2. Host setup pool check

- [x] 2.1 `scripts/setup-host.sh` checks for a pool named `leaf` instead of any pool

## 3. Verification

- [x] 3.1 `openspec validate --all --strict` passes
- [x] 3.2 Backend tests, fmt, and clippy for the touched crates pass on the reachable toolchain
