# Proposal

## Why

A fresh Alkalines Leaf panel currently arrives with preconfigured resources: the dev stack seeds a node and allocations, and the e2e suite writes its own node, IP group, and storage pool into the shared dev database. That is the opposite of Pelican and Pterodactyl, where a fresh panel has no nodes and no configuration until an administrator creates them, and a node connects only after the administrator copies the node's generated `config.yml` to the node machine.

The node bootstrap also does not follow that model. The panel issues a short-lived read credential and a one-time enrollment token, and the operator has to issue node certificates out of band. A node should instead receive a long-lived node token pair in a generated `config.yml`, use it to enroll its own certificate and fetch its desired configuration, and prove to the panel that it is the node that was configured.

## What Changes

- **BREAKING** Remove the dev seed of the `agent`/`node-1` nodes, their allocations, and the shared e2e database usage. Fresh installs and the dev stack start with no nodes, IP groups, storage pools, or allocations; the e2e suite runs in its own database so its fixtures never appear in the dev panel.
- **BREAKING** Replace the short-lived node-read credential and one-time enrollment token with one long-lived node token per node (`token_id` = the node id, `token` = a generated secret). The node token is shown in the node's generated `config.yml` and rotated on demand.
- Node configuration is rendered as a copyable `config.yml` containing `uuid`, `token_id`, `token`, `remote`, `ca_certificate`, `api.bind`, and `system.pki_dir`. The node detail screen shows the file instead of the deployment command and enrollment token controls.
- The node agent reads `config.yml`, generates a key pair and CSR, enrolls with the panel using its node token, writes the signed certificate and CA, serves its mTLS control endpoint, and fetches its desired configuration from the panel. The agent verifies the panel certificate against the configured CA; the panel verifies the node token and the node certificate.
- Node creation no longer pushes configuration to a node that has not enrolled yet. Node updates still push desired configuration when the node is reachable.
- `just dev-up`, `just dev-real`, `just dev`, `just node-up`, and the screenshots/e2e scripts start from an unconfigured panel; the administrator registers a node and saves its `config.yml` to the node before starting the node agent.
- **BREAKING** Remove `leaf-agent --pki-init`, `leaf-agent --issue-node-cert`, `leaf-api pki issue-node`, and the `pki-init`/`agent-issue-cert` dev recipes. The panel's `pki init` remains the one place that creates the deployment CA and panel client certificate.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `nodes`: node configuration document and deployment become a generated `config.yml` with a long-lived node token; token rotation, enrollment, and push behavior change.
- `node-runtime`: the node agent loads `config.yml`, enrolls its certificate, verifies the panel CA, fetches its desired configuration, and starts its control and data endpoints.
- `dev-environment`: dev stacks and e2e start from an unconfigured panel; e2e uses a dedicated database; the dev node starts only after its `config.yml` is saved.
- `panel-installer`: completing an installation leaves no nodes, IP pools, storage pools, or allocations.
- `admin-console`: the node detail configuration section shows the generated `config.yml` and token rotation instead of the deployment command and enrollment token controls.
