# Design

## Context

The node agent runs `IncusProvider` over the Incus unix socket. The panel talks to it through `agent.v1.NodeAgent` over gRPC + mTLS, and the frontend consumes generated `/api/v1` client types. The current provider has an echo console stub, zeroed stats, a directory parser that assumes raw JSON arrays, and no guest-address field. The server detail sidebar is shared by every kind and currently shows container-only pages for VMs.

## Decisions

### VNC password persistence

`IncusProvider::open_vnc` currently generates a fresh password whenever `user.leaf.vnc_password` is absent. `POST /servers/{id}/vnc/sessions` calls it once and the `/vnc` websocket proxy calls it again, so the proxy overwrites QEMU's password and noVNC authenticates with a stale password. The provider persists a generated password to the instance config (`PATCH /instances/{name}` with `user.leaf.vnc_password`) before applying it through QMP. Later calls read the same stored value, so session open and proxy agree.

### Serial console over Incus websocket

The agent's `InstanceProvider::console` calls `POST /instances/{name}/console` with `{"type":"console","width":...,"height":...}`. The response is an async websocket operation with `metadata.fds["0"]` (data) and `metadata.fds["control"]` (control). A new `IncusTransport::websocket` method opens a websocket over the Incus unix socket (`tokio-tungstenite` + `tokio::net::UnixStream`); `IncusApi::console` connects both fds. The provider bridges `ConsoleInput::Data` to the data socket and `ConsoleInput::Resize` to `{"command":"window-resize","args":{"width":"...","height":"..."}}` on the control socket. The frontend sends the panel's existing resize JSON frame when the terminal fits or the window resizes.

### Live stats and guest IP

`IncusProvider::stats` reads `GET /instances/{name}` for the configured memory limit and `GET /instances/{name}/state` for CPU usage, memory usage, disk usage, network counters, and guest addresses. CPU percentage is derived from the delta of `cpu.usage` between samples, cached per instance in the provider; the first sample is zero. Memory limit comes from `limits.memory`, falling back to state `memory.total`. Network bytes are summed across interfaces; disk used sums `disk.*.usage`. The first global IPv4 address on a non-loopback interface is the guest IP.

`InstanceStats` gains an optional `guest_ip` field, carried through the existing gRPC stats stream and HTTP `StatsMessage`/`/resources` response. The frontend monitoring hook polls `/api/v1/servers/{id}/resources` once per second, keeps a bounded in-memory sample buffer for the chart ranges, and exposes the latest guest IP. The sidebar tiles, Console page, and Monitoring page share the same query key.

### Files envelope

Incus returns directory listings as `{"type":"sync","metadata":["bin",...]}` while regular file GETs return raw bytes. `directory_names` accepts the Incus envelope (and the raw array used by fakes), so `list_files` works for VMs and containers.

### Kind-specific pages

The server sidebar filters by kind: VMs omit Startup, Databases, and Network (allocations), while containers and game servers keep them. The Startup, Databases, and Network routes redirect a VM to the server Console, matching the existing Rescue guard pattern. The SFTP credentials card is omitted for VMs because SFTP is served by Wings, not Incus.

### VM disks

`StorageService::server_disks` first reads recorded `server_disks`; when none exist for a server with a provider id, it returns the server's root disk derived from the recorded disk size (`root`, pool `leaf`, format `raw`). This makes the existing `/servers/{id}/disks` endpoint useful for VMs without introducing a new provider RPC. Full Incus device enumeration remains out of scope.

## Risks

- Incus VM state without a guest agent reports `cpu.usage = -1` and may omit disk usage; the provider reports zero for unavailable counters rather than inventing values. Memory and network state are available from the host-side VM state.
- Existing tests pin container-oriented VM sidebar expectations and echo console behavior; they are updated with the new kind and console behavior rather than weakened.
