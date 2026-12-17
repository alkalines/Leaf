# The Wings remote contract

What the Wings fork calls on the panel, captured from the fork's own debug
output and source (`node/wings/remote`). `wings-shim` answers these in the
panel's place; this file is the shim's source of truth and changes together with
it.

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

The shim checks the `Authorization` header and refuses anything else. A 4xx is
not retried by Wings; a 5xx is retried with exponential backoff for 30 seconds,
so a deliberate refusal must be a 4xx.

## Endpoints

Each row is the call as the fork writes it, the response the shim returns, and
what Wings does with it.

### `GET /servers?page=0&per_page=50`

The boot list: every server this node should run.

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
its list.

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

The shim records the outcome. An empty body with `204` is what Wings expects
back.

### `POST /servers/{uuid}/archive`

```json
{ "successful": true }
```

### `POST /servers/{uuid}/transfer/{state}`

`{state}` is `success` or `failure`, and the body is empty.

### `POST /servers/{uuid}/container/status`

```json
{ "data": { "previous_state": "starting", "new_state": "running" } }
```

Wings reports every state change here. The shim records it, so the agent can
report the instance's state without asking Wings directly.

### `POST /servers/reset`

Empty body. Wings calls it once after boot, to clear servers it left in
`installing` or `restoring`.

### `POST /activity`

```json
{ "data": [{ "...": "a models.Activity record" }] }
```

### `POST /sftp/auth`

```json
{
  "type": "password",
  "username": "user",
  "password": "secret",
  "ip": "127.0.0.1",
  "session_id": null,
  "client_version": null
}
```

The response names the server and its permissions:

```json
{ "server": "<uuid>", "user": "user", "permissions": ["*"] }
```

A `4xx` here is Wings' "invalid credentials" path, so the shim must answer `401`
for a wrong pair rather than `200` with an empty body.

### `GET /backups/{backup}?size={bytes}`

```json
{ "parts": [{ "url": "http://127.0.0.1:8081/api/remote/backups/part", "part_number": 1 }] }
```

### `POST /backups/{backup}` and `POST /backups/{backup}/restore`

Both take a body the shim records and answer with an empty `204`.

## What the shim deliberately does not implement

The backup upload and restore endpoints from task 2.6 are recorded by the shim:
`GET /backups/{backup}?size={bytes}` answers one part, and `POST /backups/{backup}`
and `POST /backups/{backup}/restore` record the request and answer `204`. Any
endpoint the fork calls that is not listed above answers `404` and names the
path in its log, so the gap is visible in a run.
