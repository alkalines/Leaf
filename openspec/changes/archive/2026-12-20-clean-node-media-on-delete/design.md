# Design

## Context

`MediaService::delete_template` and `delete_iso` delete only the repository row; `NodeGatewayParity::delete_media` exists but has no caller. `provider-incus::delete_media` calls `DELETE /images/{id}` directly, and Incus resolves that path as a fingerprint prefix only — the panel knows the template name (the alias created at download), not the fingerprint.

## Goals / Non-Goals

**Goals:**

- Deleting a template removes the node image and its aliases; deleting an ISO removes its custom volume.
- Re-adding a template with the same name after deletion succeeds.
- A host with any pre-existing Incus pool still gets the `leaf` pool from `setup-host.sh`.

**Non-Goals:**

- Tracking the fingerprint returned by downloads in the panel; the alias lookup stays in the provider.
- Retrying node cleanup in the background; a failed node cleanup is left for the administrator.

## Decisions

- **Provider resolves the alias.** `provider-incus::delete_media` for a template lists `/images?recursion=1`, matches the given id against a fingerprint or any alias name, and deletes the matching fingerprint. No URL-encoding of alias names with spaces, and an unknown id returns `NotFound`.
- **Best-effort node cleanup in the service.** After the repository delete, the service calls `delete_media` on every node and ignores `NotFound` and `Unsupported` and any node failure: the panel's record is already gone, and a node that is down must not turn a completed deletion into an error. The stale image remains visible to an administrator on the node.
- **Setup script checks the pool it needs.** `setup-host.sh` checks for a pool named `leaf` by name rather than any pool, because the provider creates instances with `pool: leaf`.

## Risks / Trade-offs

- A node unreachable during deletion keeps the image; documented behavior, not a data loss risk.
- `GET /images?recursion=1` lists every image on the node; template deletion is a rare administrative action, so the cost is acceptable.
