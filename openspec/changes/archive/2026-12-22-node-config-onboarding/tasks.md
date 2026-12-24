# Tasks

## 1. Node token model and panel configuration

- [x] 1.1 Replace node credential/enrollment expiry logic with one long-lived node token in `domain-nodes` and persistence; keep the existing DB column mapping without a schema migration.
- [x] 1.2 Update `NodeService` to issue a token on registration, verify token pairs, rotate tokens without expiry, render `config.yml` for deployment, and stop pushing configuration on registration.
- [x] 1.3 Update `http-nodes` configuration, deployment, enrollment, and rotation handlers to the new semantics while preserving existing DTO shapes.
- [x] 1.4 Update node-facing authentication in `http-remote`, `http-operations`, and `http-backups` to verify node token pairs.
- [x] 1.5 Update `app-nodes`, `http-nodes`, `domain-nodes`, `persistence`, `http-remote`, `http-operations`, and `http-backups` tests for tokens, enrollment, and `config.yml`.

## 2. Node agent config.yml onboarding

- [x] 2.1 Add `NodeConfigFile` loading and `AgentConfig` identity/token/CA fields to `leaf-config`; require the file at startup.
- [x] 2.2 Add CSR generation to the `pki` crate and agent certificate enrollment against the panel with CA pinning.
- [x] 2.3 Update the agent to use the node token pair for Wings/shim, activity, and SFTP forwarding, serve mTLS with the enrolled certificate, and fetch/apply desired configuration with retry.
- [x] 2.4 Remove agent `--pki-init`/`--issue-node-cert` and `leaf-api pki issue-node`; update agent tests and docs.

## 3. Empty panel, dev stack, and e2e isolation

- [x] 3.1 Remove node/allocation seeding and node certificate issuance from `just dev-up`, `just dev-real`, `just node-up`, and `scripts/capture-screens.sh`; add `just agent-up` and config-file checks.
- [x] 3.2 Update `docker-compose.yml` for config-file mounts, host networking for the mock agent, and the panel's dev public URL.
- [x] 3.3 Make `just e2e` create and use `leaf_e2e` without touching `leaf`; update `scripts/e2e-api.sh`, `scripts/e2e-web.sh`, and the e2e/browser flows to write the generated `config.yml` and start the mock agent from it.
- [x] 3.4 Update `docs/agents/environment.md`, `docs/agents/node.md`, and `README.md` for the unconfigured dev stack and config.yml onboarding.

## 4. Node configuration screen

- [x] 4.1 Show the generated `config.yml` and token rotation in the node detail configuration section; remove deployment command and enrollment token controls.
- [x] 4.2 Update `frontend/src/features/admin/node-detail.test.tsx` and `frontend/e2e/flow.spec.ts` for the config.yml flow.

## 5. Verification

- [x] 5.1 Run `openspec validate --all --strict` and frontend lint/format/tests.
- [ ] 5.2 Report backend checks blocked when the Docker toolchain is unreachable; run them if access is available.
