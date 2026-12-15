# Tasks

## 1. Script

- [x] 1.1 Write `scripts/setup-wsl.sh` installing Go, protoc, mold, clang, just, Docker, Postgres, Bun, Rust nightly, and Incus, and verify a second run changes nothing
- [x] 1.2 Write `docs/agents/environment.md`, and verify every command in it runs as written

## 2. Incus and Wings

- [x] 2.1 Create the `leaf` pool, the `incusbr0` network, and the default profile, and verify a container and a VM are created, validated, and removed
- [x] 2.2 Build the Wings fork in the guest and write the dev `config.yml` pointing at `wings-shim`, and verify Wings boots and retries the remote call with backoff

## 3. Verification

- [x] 3.1 Verify `cargo build` and `cargo fmt --check` pass on the WSL guest
