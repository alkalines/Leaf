# Tasks

## 1. Repository

- [x] 1.1 Create `.gitignore`, `.editorconfig`, and the `CLAUDE.md` link, and verify `git status` is clean after the initial commit
- [x] 1.2 Add the Wings fork as the `node/wings` submodule, and verify `git submodule status` reports it

## 2. Backend workspace

- [x] 2.1 Add `rust-toolchain.toml`, `.cargo/config.toml`, and `bacon.toml`, and verify `cargo build` uses Cranelift
- [x] 2.2 Create every crate in the architecture map with its internal dependencies and crate doc, and verify `cargo build` succeeds
- [x] 2.3 Add the external workspace dependencies and run `cargo hakari`, and verify `cargo hakari verify` passes

## 3. Frontend

- [x] 3.1 Scaffold Vite + React + TanStack with shadcn, Tailwind v4, and Biome, and verify `bun run build` and `bun run lint` pass
- [x] 3.2 Add the folder structure and placeholder route with the `package.json` scripts, and verify the build serves the placeholder

## 4. Root

- [x] 4.1 Add `docker-compose.yml`, `.env.example`, `justfile`, and the initial `README.md`, and verify `just --list` shows every recipe
- [x] 4.2 Run `cargo build`, `cargo hakari verify`, `cargo clippy --workspace`, `bun run build`, and `bun run lint`, and verify all pass before the initial commit
