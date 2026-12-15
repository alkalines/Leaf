# Leaf

Hosting panel: VPS (VMs and containers via Incus) and game servers (fork of Pelican Wings).

Prerequisites on Windows: Rust nightly, Bun, Docker Desktop, `just`, `cargo-nextest`, `cargo-hakari`, `bacon`.

The node (Incus and Wings) runs on WSL2. `just setup-node` prepares everything inside the guest: Go, protoc, mold, Docker, Postgres, Incus with storage and network, the Rust toolchain with Cranelift, and the Wings fork built with the dev `config.yml`. Details in `docs/agents/environment.md`.

Recipes: `just --list`.
