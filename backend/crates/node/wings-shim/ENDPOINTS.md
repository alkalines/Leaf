# The Wings remote contract

What the Wings fork calls on the panel, captured from the fork's own debug
output and source (`node/wings/remote`). `wings-shim` answers these in the
panel's place; this file is the shim's source of truth and changes together with
it.

The shim is fed by the node agent through the control endpoint (`POST
/v1/actions` over mTLS). The agent applies each game server's runtime record
and publishes it to the shim before Wings fetches the list. The record carries
only the provider id, kind, resources, image, network addresses, and game
runtime spec, and its settings mark `allocations.firewall_owned_ports: true` so
Wings publishes no Docker host ports and the node firewall owns the public
ports. A game server's data directory is placed on a node storage location
inside an allowed host parent: the agent creates the directory and links
Wings' `<system.data>/<uuid>` path to it before Wings starts the server.

Browser console, VNC, and file traffic does not cross this contract. The node's
data port serves `/v1/console/{instance}`, `/v1/vnc/{instance}`, and
`/v1/files/{instance}/{download,upload}` with a single-use ticket the node
mints for the panel; the panel's console and signed file routes relay to the
data port over the panel certificate when the node's relay policy is
`fallback` and the browser cannot reach the data URL, and never relay when the
policy is `never`. SFTP stays Wings' own listener (port 2022 by default),
reached through the node's SFTP alias or a tunnel hostname.

The fork is a submodule pinned to the version this file was captured from. When
the submodule moves, re-capture: a call the shim does not answer is a 404 in
Wings' log, and a field it answers wrongly is a server that never boots.

## Where the base URL comes from

`/etc/pelican/config.yml` on the node sets `remote: http://127.0.0.1:8081`. The
fork appends `/api/remote`, so every path below is relative to
`http://127.0.0.1:8081/api/remote`.

The dev node identity in that file is `token_id: leaf-dev-node`, `token:
leaf-dev-token`.

## What every request carries

```
User-Agent: Pelican Wings/v<version> (id:<token_id>)
Accept: application/json
Content-Type: application/json
Authorization: Bearer <token_id>.<token>
```

The shim checks the `Authorization` header and refuses anything else with `403`,
including an unknown, wrong, or expired node credential. A 4xx is not retried
by Wings; a 5xx is retried with exponential backoff for 30 seconds, so a
deliberate refusal must be a 4xx. The credential's token id names the calling
node, and a server addressed by the request must belong to that node or to one
of the two nodes of an active transfer; otherwise the answer is `403`.

## Endpoints

Each row is the call as the fork writes it, the response the shim returns, and
what Wings does with it.

### `GET /servers?page=0&per_page=50`

The boot list: every server assigned to the calling node.

```json
{
  "data": [
    {
      "uuid": "6a1c1f1e-0000-4000-8000-0000000000b1",
      "settings": { "...": "raw JSON, passed to the process" },
      "process_configuration": { "...": "raw JSON, passed to the process" }
    }
  ],
  "meta": {
    "current_page": 0,
    "from": 1,
    "last_page": 1,
    "per_page": 50,
    "to": 1,
    "total": 1
  }
}
```

Wings calls this once per page while `last_page` is greater than the current
page. `settings` and `process_configuration` are `json.RawMessage` on the Wings
side, so the shim forwards what the agent gave it rather than modelling it.

### `GET /servers/{uuid}`

One server's configuration, fetched before the process starts.

```json
{
  "settings": { "...": "raw JSON" },
  "process_configuration": { "...": "raw JSON" }
}
```

A `404` here means the panel does not know the server, and Wings drops it from
its list. A server assigned to another node answers `403`, except while an
active transfer includes the calling node as either end; then both the old and
the new node may read the server's details.

### `GET /servers/{uuid}/install`

The installation script, used on a first install and on a reinstall.

```json
{
  "container_image": "ghcr.io/pelican/installers:alpine",
  "entrypoint": "ash",
  "script": "#!/bin/ash\necho installing\n"
}
```

### `POST /servers/{uuid}/install`

```json
{ "successful": true, "reinstall": false }
```

The shim records the outcome and moves the server's state: success leaves
`installing` and records the install time, failure becomes `install_failed`, or
`reinstall_failed` when the report marks a reinstall. A suspended server stays
suspended, and a server created from a backup starts its recorded restore once
the install completes. An empty body with `204` is what Wings expects back.

### `POST /servers/{uuid}/archive`

```json
{ "successful": true }
```

### `POST /servers/{uuid}/transfer/{state}`

`{state}` is `success` or `failure`, and the body is empty. Only the new node
may report `success`; the old node's success answers `403`. Either node may
report `failure`. A report without an active transfer answers `409`.

### `POST /servers/{uuid}/container/status`

```json
{ "data": { "previous_state": "starting", "new_state": "running" } }
```

Wings reports every state change here. The shim records it and uses the latest
reported state for the server's condition while it is fresh, discarding it
after the freshness window.

### `POST /servers/reset`

Empty body. Wings calls it once after boot, to clear servers it left in
`installing` or `restoring_backup`: those return to their prior state, an
interrupted restore is recorded as failed with a node-restart reason, and
in-progress transfers involving the node are marked failed. Suspended and
failed install states remain.

### `POST /activity`

```json
{ "data": [{ "...": "a models.Activity record" }] }
```

### `POST /sftp/auth`

```json
{
  "type": "password",
  "username": "user.server",
  "password": "secret",
  "ip": "127.0.0.1",
  "session_id": null,
  "client_version": null
}
```

`type` is `password` or `public_key`; for `public_key`, `password` carries the
authorized key line. `username` is the user's username and the server's full or
short identifier separated by a dot. The shim forwards the request to the
panel's `POST /api/remote/sftp/auth` with the node credential and returns the
panel's answer:

```json
{ "server": "<uuid>", "user": "user", "permissions": ["*"] }
```

The panel owns the SFTP accounts and records a refusal as an activity event. A
`4xx` here is Wings' "invalid credentials" path, so the panel answers `401`
for a wrong password or key, `403` when the user lacks `file.sftp`, and `429`
after repeated failures inside the throttle window. When the panel is
unreachable the login fails with an error.

### `GET /backups/{backup}?size={bytes}`

The presigned upload parts for an in-progress backup on an S3-compatible host:

```json
{
  "parts": ["http://127.0.0.1:9000/bucket/key?X-Amz-Algorithm=...&X-Amz-Signature=..."],
  "part_size": 5242880,
  "max_concurrent_uploads": 5
}
```

The shim starts the multipart upload, presigns one URL per part within the S3
part-size bounds, and caps concurrent uploads. It refuses a completed backup
with `409`, a non-S3 host with `400`, and a backup belonging to another node
with `403`.

### `POST /backups/{backup}`

```json
{
  "checksum": "abc123",
  "checksum_type": "sha1",
  "size": 1024,
  "successful": true,
  "parts": [{ "etag": "\"e1\"", "part_number": 1 }]
}
```

The shim completes or aborts the S3 multipart upload, forwards the report to
the agent's backup operation, and answers with an empty `204`. A report from a
foreign node is refused with `403`.

### `POST /backups/{backup}/restore`

```json
{ "successful": true }
```

The shim forwards the restore outcome to the agent's restore operation and
answers with an empty `204`.

## What the shim deliberately does not implement

Any endpoint the fork calls that is not listed above answers `404` and names
the path in its log, so the gap is visible in a run.
