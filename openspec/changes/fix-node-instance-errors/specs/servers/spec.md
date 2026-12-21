## ADDED Requirements

### Requirement: Missing instance power failure names the missing instance

When a power action reaches a node that reports the server's instance as absent, the server SHALL enter the `error` state with the failure reason `instance not found`, and the power action record SHALL fail with that same reason.

#### Scenario: Starting a container whose instance is gone

- **WHEN** a user starts a stopped container whose instance no longer exists on its node
- **THEN** the server enters the `error` state with the failure reason `instance not found` and the power action record fails with `instance not found`
