# Tasks

## 1. Certificates and crypto

- [ ] 1.1 Implement the certificate authority in `pki` (`init`, `issue_node_cert`, `issue_panel_client_cert` into `PKI_DIR`), and verify unit tests cover issue→verify round trips
- [ ] 1.2 Implement Argon2 hashing and TOTP in `crypto` behind the `PasswordHasher` port, and verify hash/verify and TOTP code generation/validation tests pass

## 2. Agent pool

- [ ] 2.1 Implement `AgentPool` with lazy connect and reconnection, and verify the `NodeGateway` contract suite passes against a spawned mock agent

## 3. Jobs

- [ ] 3.1 Implement the apalis-backed `JobQueue` adapter, and verify the job contract suite passes against the fakes in unit tests and against Postgres in `just test-db`

## 4. Verification

- [ ] 4.1 Run `just verify` and verify all steps that exist so far are green
