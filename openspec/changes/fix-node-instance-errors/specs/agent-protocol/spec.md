## ADDED Requirements

### Requirement: Instance operation errors keep their kind

The panel SHALL map a node agent status for an instance operation back to the domain error its gRPC code names: `NOT_FOUND` to a not-found error naming the instance, `INVALID_ARGUMENT` to validation, `ALREADY_EXISTS` and `FAILED_PRECONDITION` to conflict, `PERMISSION_DENIED` to forbidden, `UNIMPLEMENTED` to unsupported, `RESOURCE_EXHAUSTED` to too many requests, and `UNAVAILABLE` to unavailable.

#### Scenario: Missing instance reports not found

- **WHEN** the panel sends `PowerInstance` for an instance the node reports as absent
- **THEN** the panel receives a not-found error whose text is `instance not found`, not an unavailable error

#### Scenario: Unsupported operation keeps its name

- **WHEN** an instance operation is unsupported by the node
- **THEN** the panel receives an unsupported error naming the operation once

### Requirement: Status reasons carry no display decoration

For `UNAVAILABLE` and `UNIMPLEMENTED` statuses the agent SHALL put only the dependency detail or the operation name in the status message, so the panel's re-wrapping does not duplicate `unavailable` or `unsupported operation`.

#### Scenario: Unavailable reason is not duplicated

- **WHEN** an instance operation fails because the node's dependency is unavailable
- **THEN** the panel receives an unavailable error whose text ends in a single `unavailable`
