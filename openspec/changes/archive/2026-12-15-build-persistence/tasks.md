# Tasks

## 1. Schema

- [x] 1.1 Write the migration set for `users`, `nodes`, `servers`, `allocations`, `power_actions`, and the job tables, and verify `just migrate` creates every table on a clean `just dev-db` database
- [x] 1.2 Add the SeaORM entities for the tables in `db-entities`, and verify `cargo build -p leaf-db-entities` succeeds

## 2. Repositories

- [x] 2.1 Write the generic contract suite for `UserRepository` and `NodeRepository`, and verify it passes against the in-memory fakes in unit tests
- [x] 2.2 Implement `PgUserRepository` and `PgNodeRepository` with explicit row↔domain mapping, and verify the contract suites pass against them in `just test-db`
- [x] 2.3 Write the generic contract suite for `ServerRepository` (including allocations and power actions), and verify it passes against the in-memory fakes in unit tests
- [x] 2.4 Implement `PgServerRepository` with allocation and power-action persistence, and verify the contract suite passes against it in `just test-db`

## 3. Verification

- [x] 3.1 Run `just verify` and verify the persistence steps that exist so far are green
