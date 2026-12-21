# Tasks

## 1. Image type travels with the download

- [x] 1.1 Add `instance_kind` to `DownloadMediaRequest` in the agent protocol, `instance_kind: Option<InstanceKind>` to `MediaDownload`, and the kind parameter through `NodeGatewayParity::download_media`, its fakes, the agent client, and the gRPC mapping; verify the workspace compiles and the fakes record the kind
- [x] 1.2 `app-media` passes the template's kind on every template download; verify the service test asserts it
- [x] 1.3 `provider-incus` requests `image_type: virtual-machine` for a VM template and `container` for a container template on an Incus download; verify with red-then-green provider tests

## 2. Clean failure reasons

- [x] 2.1 The agent reports `Unavailable` failures as their detail message; verify the mapping test
- [x] 2.2 The agent client stops prefixing node ids and re-wrapping node-reported failure reasons; verify the `reported_failure` unit test and the agent-client pool tests

## 3. Verification

- [x] 3.1 `openspec validate --all --strict` passes
- [x] 3.2 Backend tests, fmt, and clippy for the touched crates pass on the reachable toolchain; container-only `just verify` checks are named in the report because Docker stays unreachable
