# Design

## Context

See `proposal.md` - Why. The backend already exposes `POST /servers/{id}/rebuild` and `PUT /servers/{id}/root-password`, and the generated client already carries `rebuildServer` and `setServerRootPassword`. The server sidebar has no Operating system route, the VM creation dialog sends `image: "images:alpine/3.22"` and leaves Template optional, and `provider-incus` calls Incus rebuild without stopping the instance, sends the template as a raw alias, refuses stopped VMs, and runs `chpasswd` without stdin.

## Goals / Non-Goals

**Goals:**
- Use the existing server lifecycle endpoints without changing the HTTP API schema or regenerating the client.
- Make the VM creation dialog require an OS template and send `template_id`.
- Make Incus rebuild work for running and stopped VMs and resolve remote image aliases.

**Non-Goals:**
- Setting the root password during creation (the OS page changes it after creation).
- Changing VNC password or keymap settings.
- Adding OS management for containers or game servers.
- Reworking the admin Operating Systems screen.

## Decisions

- **Operating system page is VM-only.** Add `/servers/$serverId/os` and a sidebar link gated by `server.kind === "vm"` and `access.fullAccess || access.can("settings.reinstall")`. The route redirects other kinds and callers to Console, mirroring the Rescue route. The root password form is shown only for `access.fullAccess` and disabled while the server is not running, matching the backend rules.
- **Rebuild sends the template name.** The existing rebuild request takes the OS template name string, not its id. The select stores the template id and resolves the selected template's `name` for the request.
- **No API schema changes.** `CreateServer` already accepts `template_id`; the dialog stops sending a hardcoded `image` and requires a template choice. This avoids changing the OpenAPI document and generated client.
- **Root password via stdin.** `chpasswd` reads `user:password` from stdin, so the exec command becomes `sh -c 'printf "%s\n" "$INPUT" | chpasswd'` with the entry in the `INPUT` environment variable, keeping the password out of process arguments.
- **Incus rebuild sequence.** Incus requires an instance to be stopped before rebuild. The provider force-stops a running instance, calls rebuild with `image_source(&template)` so `images:` and `ubuntu:` aliases resolve to their simplestreams remote, starts the instance again, applies the hostname for containers, sets the root password, and stops it again when it started stopped. VM hostname changes remain unsupported and the form does not offer a hostname field.

## Risks / Trade-offs

- [VM image lacks the Incus agent] → the password step fails and the rebuild reports the node's error on the server.
- [Template list unavailable or empty] → the reinstall form has no selectable OS and the page explains that no VM templates are available.

## Migration Plan

No database or API migration; the change is additive to the interface and fixes provider behavior.
