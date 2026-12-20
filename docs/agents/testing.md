# Tests

Three levels, from fastest to most complete. `just verify` runs them all.

## Unit (`just test`)

`cargo nextest run --workspace`, in memory, in seconds: no Docker, database or network.

- `domain`: test the rules directly (state transitions, value object validation).
- `app`: services assembled over **fakes**. Every `domain-*` exposes the `fakes` module behind the `fakes` feature (`InMemoryUserRepository`, `FakeNodeGateway`, `FakeJobQueue`, `FixedClock`), used in `[dev-dependencies]`.
- `http`: routers tested in memory with `tower::ServiceExt::oneshot`, with services assembled over fakes.
- `node`: `MockProvider` and fakes of `IncusApi`/`WingsClient` behind traits.
- **Contract:** every port has a generic test suite that runs against the fake and against the real adapter (the real one runs at the database or E2E level).

Does a unit test need the database? The test is in the wrong layer: move it up to the service, with fakes.

## Database (`just test-db`)

Only the `persistence` crate, in `persistence/tests/`, with `required-features = ["db-tests"]`, plus the `jobs` queue suite. It uses the Postgres already running (`just dev-db`) through a dedicated `leaf_test` database that `just test-db` creates and migrates, so it can run while the dev stack owns `leaf`; the suites share `leaf_test` and serialize with an advisory lock, clearing their tables per test. Test containers (testcontainers and the like) stay out of the project: the real database always comes from `just dev-db`.

## E2E (`just e2e`)

The recipe brings everything up from scratch: a clean Postgres, migrations, dev certificates, agent (mock), api, worker and Vite in the background. It waits for `GET /api/v1/health`, runs both E2E suites and tears the processes down at the end, even on failure. It exits non-zero if any step fails.

- **API** (`e2e` crate, `reqwest` + `tokio-tungstenite`, URL in `E2E_API_URL`): `POST /users` → `POST /sessions` → `GET /users/me` → admin `POST /nodes` → node `online` → `POST /servers` → `running` → stats WS receives data → console WS echoes input → `POST /servers/{id}/power-actions` stop then start → `DELETE /servers/{id}`.
- **Browser** (Playwright in `frontend/e2e/`): the same flow through the interface: register, login, create a server, see the chart, type in the console.

New behavior the flow does not cover enters the E2E in the same task.
