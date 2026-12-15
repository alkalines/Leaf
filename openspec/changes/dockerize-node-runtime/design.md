# Design

## Context

The node stack today is a hand-installed Ubuntu guest: systemd runs Incus (`incusd`) and Docker, the Wings fork is built with host Go, and the agent reaches them on loopback (`provider-incus` through the unix socket, `provider-wings` through HTTP). Everything the node needs is what a privileged systemd container can also provide, which is how the toolchain half already works (`docker/backend.Dockerfile`). Constraints that shape the design: Incus requires root and host tools (`ip`, `rsync`, `tar`, `unsquashfs`, `xz`); it manages cgroups itself, so the container must see the host's cgroup tree; VMs need `/dev/kvm`; Wings needs a working Docker daemon and runs as root writing `/etc/pelican`; and the panel must reach the agent over the network, since it is no longer in the same container as the stack.

## Goals / Non-Goals

**Goals:**

- `just node-up` on any Linux host or WSL2 guest with Docker produces a working node: Incus (pool, network, profile), nested Docker, the Wings binary, and a way to run the real-provider agent and Wings.
- Identical commands on both platforms; no `wsl` invocations in the primary path.
- Node state survives restarts but is disposable (`just node-clean`) for a truly fresh panel run.
- Degradation is explicit: no KVM means "VMs unavailable", said at bring-up, not discovered at the first VM creation.

**Non-Goals:**

- Production deployment, multi-host nodes, or a hardened container: the node container is host-coupled and privileged by design.
- Changing the agent, providers, shim, or protocol code; the change is environment, compose, and recipes.
- Running the panel stack, Postgres, or the mock agent in the node container.
- `dir` → `zfs`/`btrfs` storage: the `dir` pool stays, for the same kernel reasons as before.

## Decisions

- **A systemd-enabled Ubuntu image (`docker/node.Dockerfile`), not a bare process container.** Incus expects an init-managed environment (`/sbin/init`, mounts, socket activation) and its daemon is root and systemd-coupled; fighting that with a hand-rolled supervisor repeats what systemd already does. The image installs the same package set as `scripts/setup-wsl.sh` (Incus with `qemu`, `ovmf`, `qemu-system-modules-spice`, `dnsmasq` disabled as a service, Docker) plus the agent's host tools. Base: `ubuntu:26.04` — the release whose archive carries `incus` (noble's does not), so the image and the WSL guest install the same packages from the same source, and the tag exists as a container base. *Alternative rejected: separate Incus and Wings containers* — Wings must talk to Docker on its own node and the agent must reach Incus on loopback; splitting them adds network plumbing between privileged containers for no isolation gain, since both would be privileged anyway.

- **Privileged container with host cgroups, `/dev/kvm` passthrough, and `/lib/modules` bind.** `privileged: true` gives the capabilities Incus needs; `/sys/fs/cgroup` is mounted read-write (a visible mount is not delegated cgroups, but privileged avoids the delegation problem — the Incus docs' concern about "mounted ≠ delegated" applies to unprivileged containers); `/dev/kvm` is mapped when present; `/lib/modules` makes kernel modules resolvable for nested Docker. These are host-coupling choices, documented as such, not security choices.

- **`/dev/kvm` reaches the container through a privileged `mknod`, not a compose device mapping.** The compose spec's `devices` long form with `required: false` (which would express "when present") is rejected by Compose 5.8.1, and a hard mapping fails container creation on a host without KVM — breaking the degradation scenario. Instead `node-init.sh` creates the device node (c 10, 232) and probes by opening it: open succeeds → VMs available; open fails with ENODEV → the node reports VMs unavailable and proceeds with containers and game servers. *Alternative rejected: a compose override file adding the mapping on KVM hosts* — two files to keep in sync for a condition the privileged container can detect itself.

- **`docker compose` profile `node`, one long-lived `node` service.** It boots systemd as PID 1 (`/sbin/init` entrypoint); a baked `node-init.service` oneshot unit runs `docker/node-init.sh` on every boot: start `incus.socket incus` and `docker`, then idempotently create the `leaf` pool / `incusbr0` network / default profile (the exact `grep -q .` guards from `scripts/setup-wsl.sh`), place the Wings binary from the shared volume, write `/etc/pelican/config.yml` with `remote: http://127.0.0.1:8081`, and report ready. The same script is the manual re-run entry (`just node-init`). Agent port `7171` is published (`127.0.0.1:17171:7171`) so the panel's node registration can dial it. *Alternative rejected: `docker compose run` one-shots per command* — Incus's daemon and its state outlive any single command, so the node is a service, not a run.

- **The Wings binary from the shared `wings-out` volume, never built in the node image.** `wings-build` already compiles the fork in a stock Go container and leaves the binary in `wings-out`; the node image mounts that volume at `/usr/local/bin/wings-src`. The image needs no Go at runtime. This keeps one build path for Wings, exactly as today. *Alternative rejected: building Wings inside the node image* — doubles the Go dependency and makes every node image rebuild a Go build.

- **`node-agent.sh` execs the agent against the container's Incus socket.** The agent binary is compiled by the existing `backend` toolchain service (`cargo build -p leaf-agent --release` into the bind-mounted checkout) and `node-agent.sh` runs it from `/workspace` inside the node container, with `AGENT_PROVIDER=real`, `AGENT_PKI_DIR` pointing at the shared `data/pki` bind mount, and the node's certificate issued by `just agent-issue-cert`. The agent reaches Incus at its default socket path inside the container and Wings on loopback — no code changes, only environment. *Alternative rejected: a dedicated agent image* — the agent is already buildable in the existing toolchain; a second image adds a build path for a process that is dev-run, not deployed.

- **mTLS stays end-to-end.** The panel connects to `127.0.0.1:17171` → container `7171`; the certificate the agent serves is issued for the node name the panel registered, so TLS verification is unchanged by the port mapping. This preserves the "no TLS-less path, not even behind a dev flag" rule.

- **KVM degradation is checked at bring-up, not first VM.** `node-init.sh` probes `/dev/kvm` inside the container: present → VMs available; absent → it prints that VMs are unavailable and proceeds. Nested Docker failing to start produces a named error (the docker daemon as the failing unit) rather than letting systemd's failure cascade into an Incus-shaped message. This is the `node-runtime` spec's degradation requirement.

- **WSL recipes stay as a Windows-only fallback, not deleted and not the Linux path.** `setup-node-wsl` (running the untouched `scripts/setup-wsl.sh`), `incus-status-wsl`, `wings-wsl` keep working for a Windows workstation that wants host-native Incus inside its guest; the Linux runbook and README document only the Docker node, because a Linux host already has the kernel the container needs and running a VM guest for it is pure overhead. The recipes rename away from their bare names so no Linux reader follows the Windows path by accident. `scripts/setup-wsl.sh` itself is untouched.

## Risks / Trade-offs

- [Privileged host-coupled container is not a security boundary] → accepted and stated: this is a dev/CI node on a workstation, the same trust level as the WSL guest it replaces; it is never exposed beyond loopback.
- [Incus inside a Docker application container is not an upstream-supported configuration] → the supported path (bare metal / VM) remains available via the WSL/host recipes; the Docker path is validated by the integration scenarios in this change's tasks, and failures there are reported as capability limits, not retried blindly.
- [Nested Docker depends on host kernel modules (`iptables`, `bridge`, `overlay`, veth) that a minimal kernel may lack] → `node-init.sh` fails naming Docker and the missing kernel support; the runbook lists `modprobe` host-side preflight for kernels without them autoloaded.
- [Cgroup v2 nesting under a Docker daemon on systemd hosts] → privileged plus the host cgroup mount is the standard systemd-in-docker arrangement; if a specific host (e.g. cgroup v1, or `docker --rootless`) breaks it, `node-init.sh` reports which daemon failed rather than hanging; the WSL path remains the fallback.
- [Docker's `FORWARD` policy can cut Incus instance networking, now from two daemons (host + nested)] → the existing README fix (accept rules on `incusbr0`) applies host-side; the runbook restates it for the containerized layout and keeps the connectivity probe.
- [Image build is slow (qemu, ovmf, Docker, Incus)] → one-time, cached in the image layers; `node-clean` drops volumes, not the image, so resets stay fast.
- [Published agent port on loopback only] → deliberate: a dev panel on the same host reaches it; remote panels are out of scope and would need the port re-published deliberately.

## Migration Plan

1. Add the image, scripts, compose service, and recipes (all additive; the existing stack and `just verify` are untouched).
2. Validate the integration scenarios from `build-real-providers` against the containerized node (container create/power/delete, Wings boot against the shim) — the same verification that change ran on WSL.
3. Update the runbook and README to lead with the Docker path; move WSL recipes to the fallback section.
4. Rollback: `just node-down` + `node-clean`; the WSL recipes still exist, so the previous environment is a `wsl` command away.

## Open Questions

- ~~Base image~~ resolved at implementation: `ubuntu:26.04` — it is published as a container base, and its archive carries the `incus` package that noble (24.04) lacks, so the image installs the same packages from the same source as the verified WSL guest. No spec or task impact.
