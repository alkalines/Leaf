# Proposal

## Why

Deleting a template or ISO in the panel only removes the database row: the image and its alias stay on every node. The leaked alias then blocks re-adding a template with the same name and keeps serving a stale image, which is exactly how a VM template downloaded as the wrong image type stays stuck after the download is fixed.

## What Changes

- **Template deletion cleans the nodes:** deleting a template removes its image and aliases from each node, resolving the template name to the node's image fingerprint first because Incus image endpoints address fingerprints, not aliases. A node that is unreachable or does not serve media does not stop the panel from deleting the template.
- **ISO deletion cleans the nodes:** deleting an ISO removes its custom volume from each node with the same best-effort rule.
- **Host setup creates the `leaf` pool:** `scripts/setup-host.sh` checks for a pool named `leaf` instead of any pool, so a host that already has a default pool still gets the storage pool the panel's instances require.

## Capabilities

### Modified

- `images` — deleting a template or ISO removes its media from each node; a node that cannot be reached does not block the deletion.

## Impact

`backend/crates/node/provider-incus` (template media delete resolves the alias), `backend/crates/app/app-media` (delete flows call the node gateway), `domain-nodes` fake gateway, and `scripts/setup-host.sh`.
