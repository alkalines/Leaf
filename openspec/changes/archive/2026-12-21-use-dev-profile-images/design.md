## Context

`backend/.cargo/config.toml` already sets the `dev` profile to Cranelift for workspace crates and LLVM `opt-level = 1` for dependencies; `release` stays on LLVM. The dev stack images in `docker/images.Dockerfile` ran `cargo build --release`, so the dev environment never used that profile.

Benchmark (pinned nightly 2026-11-07, 20 cores, source on an ext4 volume):

| Scenario | dev + Cranelift | dev + LLVM | release |
|---|---|---|---|
| Cold build | 140.9s | 205.1s | 359.4s |
| Comment in `kernel` | ~4.7s | ~5.0s | ~81s |
| New `pub fn` in `kernel` (median) | ~6.3s | ~6.1s | ~80s |
| Edit in the api `main.rs` | 1.5s | ~2.0s | ~8.4s |

## Decisions

### Default to `dev`, keep `release` selectable
A `BUILD_PROFILE` build argument (default `dev`) feeds `cargo build --profile`, and the binaries are copied from `target/debug` for `dev` and `target/<profile>` otherwise. The compose dev stack needs no extra argument. *Alternative rejected:* hard-coding `dev`, which would leave no way to build an optimized image from the same file.

### The cache mount is shared
Both profiles use the same BuildKit target cache mount; their outputs live in separate `target/debug` and `target/release` directories, so switching profiles does not evict the other.

## Risks / Trade-offs

- Debug assertions and overflow checks are on in dev binaries → arithmetic overflow that release would wrap now panics; this surfaces bugs earlier and matches `just test`.
- Unoptimized workspace crates run slower under load → acceptable for the dev stack; load measurements use `BUILD_PROFILE=release`.
