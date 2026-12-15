# Leaf

Painel de hospedagem: VPS (VMs e containers via Incus) e game servers (fork do Pelican Wings).

Pré-requisitos no Windows: Rust nightly, Bun, Docker Desktop, `just`, `cargo-nextest`, `cargo-hakari`, `bacon`.

O node (Incus e Wings) roda em WSL2. `just setup-node` prepara tudo dentro do guest: Go, protoc, mold, Docker, Postgres, Incus com storage e rede, a toolchain Rust com Cranelift e o fork do Wings compilado com o `config.yml` de dev. Detalhes em `docs/agents/environment.md`.

Receitas: `just --list`.
