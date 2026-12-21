# Design

## Context

`MediaDownload` (agent-core) carries kind, id, name, source, and source_kind but no image type, and the panel's `NodeGatewayParity::download_media` has nothing to pass. `provider-incus` builds the `POST /images` body without `image_type`, so Incus resolves a dual-type alias to its container image. Failure reasons flow provider → agent-grpc (`error.to_string()`, which renders `DomainError::Unavailable` as `… unavailable`) → agent-client (prefixes `node {uuid}: ` and wraps in `unavailable` again).

## Goals / Non-Goals

**Goals:**

- A VM template downloaded from a shared Incus alias stores the virtual-machine image; a container template stores the container image.
- The failure reason recorded on the server is the node's message, readable as-is in the interface.

**Non-Goals:**

- Re-downloading or migrating templates stored before this fix; the administrator re-creates the template.
- Changing the `DomainError::Unavailable` display used elsewhere, or the HTTP error mapping.

## Decisions

- **The panel sends the template kind, the provider maps it.** `DownloadMediaRequest` gains an `instance_kind` field (the protocol's own `InstanceKind` enum, unspecified for ISOs); `MediaDownload` gains `instance_kind: Option<InstanceKind>`; `provider-incus` maps `Vm → "virtual-machine"`, `Container → "container"`, none → omit. The domain gateway passes the kind as the wire words it already uses (`"vm"`/`"container"`/`""`), so domain crates stay free of node vocabulary.
- **One suffix, no id.** The agent reports the provider's detail for `Unavailable` errors instead of the Display form (`failure_message` in agent-grpc mapping), and agent-client stops prefixing `node {uuid}: ` and re-wrapping: the node's own message is the reason. Node context stays in the worker's logs and the server record itself.

## Risks / Trade-offs

- The gateway signature change touches every `download_media` implementation and fake in one pass; the compiler walks the list.
- Reasons lose the node id; for transfer and clone failures the message text still names the operation, and the server's node is implied by the record it is stored on.
