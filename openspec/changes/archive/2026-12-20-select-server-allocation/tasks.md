# Tasks

## 1. Backend creation and available allocation read

- [x] 1.1 Add failing router tests proving a named free allocation is bound on creation, a bound allocation returns 409, and an unknown or foreign allocation returns 404.
- [x] 1.2 Add a failing `http-nodes` router test proving a regular user lists only free allocations of a visible node with the node hostname replacing an unspecified IP, and an invisible node returns 404.
- [x] 1.3 Implement `allocation_id` on `CreateServer` and `NewServer`, select and validate the named allocation in the create service, and keep the automatic lowest-port choice when omitted.
- [x] 1.4 Implement `GET /api/v1/allocations/available?node_id=` with the slim available allocation view and register it in the router and OpenAPI document.

## 2. Frontend dialog and client

- [x] 2.1 Add a failing frontend test proving the container dialog shows an Allocation select listing the node's free allocations, sends the chosen allocation id, omits it on Automatic, and hides the select from the virtual machine dialog.
- [x] 2.2 Add the Allocation select to the container creation dialog, load the selected node's available allocations, reset the choice on node change, and send `allocation_id` only when selected.
- [x] 2.3 Regenerate the frontend client with `just gen-api` and update the Allocations row in `docs/agents/rest-api.md`.

## 3. Verification and archive

- [x] 3.1 Run focused backend and frontend tests, clippy, frontend lint and build, and formatting checks.
- [x] 3.2 Validate the specs with `openspec validate --all --strict`, sync the delta specs, and archive the change.
