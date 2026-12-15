# Tasks

## 1. Node image

- [x] 1.1 Write `docker/node.Dockerfile` (Ubuntu with systemd as PID 1, Incus with `qemu`/`ovmf`/`qemu-system-modules-spice`, `dnsmasq` installed but its service disabled, Docker, and the host tools `incusd` needs: `ip`, `rsync`, `setfattr`, `tar`, `unsquashfs`, `xz`), and verify the image builds and a container from it reaches a running systemd (`systemctl is-system-running` answers)
- [x] 1.2 Add the `node` service to `docker-compose.yml` behind a `node` profile (privileged, host `/sys/fs/cgroup`, `/lib/modules` bind, `incus-state` volume for `/var/lib/incus`, the `wings-out` volume, the repo bind mount, and `127.0.0.1:17171:7171` published; `/dev/kvm` is created by the privileged bring-up when the host has it, per design), and verify `docker compose --profile node config` validates

## 2. Bring-up and entrypoints

- [x] 2.1 Write `docker/node-init.sh`: wait for systemd, start `incus.socket incus` and `docker`, probe `/dev/kvm` and print VM availability, then idempotently create the `leaf` pool, `incusbr0` network, and default profile (guarded so a second run changes nothing) and write `/etc/pelican/config.yml` with `remote: http://127.0.0.1:8081`; verify a second invocation leaves the pool, network, and a test instance untouched
- [x] 2.2 Write `docker/node-agent.sh` and `docker/node-wings.sh`: the first runs the real-provider agent from the bind-mounted checkout (`AGENT_PROVIDER=real`, PKI dir on the shared `data/pki`), the second runs the Wings binary from `wings-out` as root against the shim; verify each script's startup path by running it against the up container
- [x] 2.3 Write the `justfile` recipes `node-up` (build + compose up + wait for init), `node-down`, `node-clean` (down + drop `incus-state`), and `node-shell`, and verify `just node-up` on a fresh state reaches the spec's "fresh host" scenario and `just node-clean` + `node-up` starts from an empty Incus
- [x] 2.4 Repoint `agent-real` at the node container (`docker compose exec node` running `node-agent.sh`), and verify the agent serves gRPC with the Incus and Wings providers registered and reachable through the published port

## 3. Degradation and recovery

- [x] 3.1 Make bring-up name the failing capability when `/dev/kvm` is absent (VMs unavailable, containers and game servers proceed) and when the nested Docker daemon cannot start (error names Docker and the kernel requirement), and verify each message by simulating the missing condition (run without the `/dev/kvm` mapping; stop the docker unit before the probe)
- [x] 3.2 Verify the Incus instance network inside the container works (launch `images:alpine/3.22`, ping the gateway) and that the host `FORWARD` fix from the README still applies with two Docker daemons; record the exact host-side commands in the runbook

## 4. Integration and docs

- [x] 4.1 Verify the real-provider flow end to end on the containerized node: a container instance created, powered, and deleted through the agent, and Wings booted against the shim reporting `finished loading configuration` — the same integration scenarios `build-real-providers` ran on WSL
- [x] 4.2 Rewrite `docs/agents/environment.md` and the README node sections for the Docker path (the only documented path on Linux; identical commands under WSL2 when a Windows workstation uses Docker Desktop), move the WSL recipes to a Windows-only fallback section under their renamed recipes (`setup-node-wsl`, `incus-status-wsl`, `wings-wsl`), and verify every documented command runs as written
- [x] 4.3 Run `just verify` and `openspec validate --all --strict`, both green

## Workflow follow-up

- Archive the change once review is satisfied, so the `node-runtime` delta merges into `openspec/specs/`.
