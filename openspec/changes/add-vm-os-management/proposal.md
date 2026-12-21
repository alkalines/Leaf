# Proposal

## Why

A VM has no page to manage its operating system: owners cannot reinstall the OS or change the root password, and the VM creation dialog sends a fixed image instead of asking which OS to install. On Incus, rebuild also fails for stopped VMs and does not resolve remote image aliases, and the root password command does not feed `chpasswd` its input.

## What Changes

- Add an Operating system page for VMs in the server sidebar, gated by the reinstall permission, showing the current OS, reinstall count and limit, a reinstall form (OS template, root password, confirmation), and a root password change form for callers with full access on a running VM.
- Make the VM creation dialog require choosing an Operating system template, remove the hardcoded default image, and send `template_id`.
- Fix Incus rebuild to stop the instance before rebuilding, resolve remote image aliases, start the instance again, allow stopped VMs, and set the root password through `chpasswd` input.
- Update the `vm-lifecycle`, `images`, and `servers` specs and the interface documentation.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `vm-lifecycle`: rebuild works on stopped VMs and from remote image templates, and root password changes reach the guest.
- `images`: VM creation requires choosing an OS template instead of a fixed default image.
- `servers`: the VM creation dialog asks for an Operating system, and VMs gain an Operating system sidebar page.

## Impact

`frontend/src/features/servers/` (creation dialog, OS page, sidebar, routes), `frontend/src/routes/_app/servers/$serverId/os.tsx`, `backend/crates/node/provider-incus`, the provider tests, `docs/agents/frontend.md`, `docs/agents/node.md`, and the owning specs.
