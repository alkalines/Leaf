# Leaf

Hosting panel: VPS (VMs and containers via Incus) and game servers (fork of Pelican Wings).

Prerequisites: Docker with the Compose plugin, Bun, and `just`. The backend toolchain — Rust nightly with Cranelift, mold, protoc, `cargo-nextest`, `cargo-hakari` — lives in `docker/backend.Dockerfile`; nothing else is installed on the host.

```console
$ just build-toolchain   # once, and after a toolchain change
$ just test              # cargo runs in the container
$ just web               # Vite on the host
```

The node (Incus and the Wings runtime) runs on WSL2. `just setup-node` prepares that guest: Incus with storage and network, Docker, Postgres, and the Wings fork built with the dev `config.yml`. Details in `docs/agents/environment.md`.

Recipes: `just --list`.
