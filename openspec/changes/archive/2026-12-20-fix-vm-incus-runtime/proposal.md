# Proposal

## Why

The real-provider Incus path now creates and starts VMs, but the server detail surface still behaves like the old container/mock stack. VM VNC sessions fail because the password is regenerated between session open and the proxy, the serial console is an echo stub, live monitoring is synthetic and the Incus provider returns zero stats, file listings fail on Incus' JSON envelope, VM disks never reach Volumes & Disks, and the server sidebar exposes container-only pages and allocation ports for VMs.

## What Changes

- **VM console:** persist a generated VNC password on the instance so the session and proxy use the same password, and implement the serial console over the Incus console websocket, including resize control frames.
- **VM guest address:** report the running guest IP from Incus instance state through the stats stream and server detail; VMs show the guest IP without a port and never show allocation ports.
- **Files on Incus VMs:** read Incus directory listings from their `metadata` envelope so the Files page works for VMs.
- **Live monitoring:** read real CPU, memory, disk, and network readings from Incus instance state and poll them for the sidebar, Console page, and Monitoring page instead of synthetic mock data.
- **Kind-specific server pages:** hide Startup, Databases, and Network (allocations) for VMs in the sidebar and route guards; keep them for containers and game servers.
- **VM disks:** return a server's root disk from its recorded specification when no disk rows exist, so Volumes & Disks shows a VM root disk.

## Out of Scope

- Full Incus custom-volume attach/detach or disk CRUD beyond the server's root disk.
- Historical monitoring storage and long-range aggregation beyond the live session buffer.
- Host Incus or Incus WebUI package installation.

## Capabilities

### Modified Capabilities

- `console`: stable VM VNC session passwords and a real Incus serial console with resize support.
- `files`: Incus VM directory listings through the file API envelope.
- `monitoring`: real live per-server stats and guest IP from Incus state.
- `servers`: kind-specific server pages and VM guest address presentation.
- `storage`: per-server disk listing includes the VM root disk.

## Impact

`backend/crates/node/provider-incus`, `backend/crates/node/agent-core`, `backend/crates/node/agent-grpc`, `backend/crates/domain/domain-nodes`, `backend/crates/infra/agent-client`, `backend/crates/app/app-storage`, `backend/crates/http/http-servers`, `backend/crates/proto`, `frontend/src/features/servers`, generated OpenAPI/client, and the owning OpenSpec specs.
