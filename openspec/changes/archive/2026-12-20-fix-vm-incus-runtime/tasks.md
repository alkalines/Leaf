# Tasks

## 1. Console and live stats

- [x] 1.1 Add red provider-incus tests for a real serial console over the Incus websocket and for a persisted VNC password; implement the unix-socket websocket transport, console relay, resize control frames, and password persistence.
- [x] 1.2 Add red provider-incus tests for stats and guest IP from Incus state; implement CPU, memory, disk, network, and guest-IP parsing and thread `guest_ip` through agent-core, proto, agent-grpc, agent-client, and HTTP `StatsMessage`.
- [x] 1.3 Add red frontend tests for the VM serial resize frame, noVNC error events, guest IP display, and live monitoring polling; implement the console and monitoring changes.

## 2. Files, pages, and disks

- [x] 2.1 Add a red provider-incus test for the Incus directory-listing envelope; parse it in `directory_names` and verify the Files page path.
- [x] 2.2 Add red frontend navigation and route tests for VM-hidden Startup, Databases, and Network pages and the SFTP card; implement kind filtering and route guards.
- [x] 2.3 Add a red app-storage test for a VM root disk when no disk rows exist; implement the root-disk fallback in `StorageService::server_disks`.

## 3. Specs and verification

- [x] 3.1 Regenerate OpenAPI and the frontend client; update docs where behavior changed.
- [x] 3.2 Run targeted provider, agent, storage, HTTP, frontend, and OpenSpec checks; verify the live VM APIs where Docker/Incus access allows.
