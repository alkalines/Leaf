## ADDED Requirements

### Requirement: Missing instance power failure names the missing instance

When a power action reaches a node that reports the server's instance as absent, the server SHALL enter the `error` state with the failure reason `instance not found`, and the power action record SHALL fail with that same reason.

#### Scenario: Starting a container whose instance is gone

- **WHEN** a user starts a stopped container whose instance no longer exists on its node
- **THEN** the server enters the `error` state with the failure reason `instance not found` and the power action record fails with `instance not found`

### Requirement: Egg variables at server creation

Server creation SHALL accept initial egg variable values keyed by environment name, resolve every egg variable from the supplied value or its default, and validate each value against its rules. A value that fails its rules or a required variable that resolves blank SHALL fail creation with a validation error naming the environment variable. Changing a server's egg SHALL validate the resulting values the same way.

#### Scenario: Creation stores supplied and default variable values

- **WHEN** a game server is created with `egg_variables` containing `USER_AGENT`
- **THEN** the stored server carries `USER_AGENT` with that value and each other egg variable with its default

#### Scenario: Missing required variable is rejected

- **WHEN** a game server is created for an egg whose `USER_AGENT` variable is required and resolves blank
- **THEN** creation fails with `422` naming `USER_AGENT` and no provisioning job is enqueued

#### Scenario: Changing to an egg with an unsatisfied required variable is rejected

- **WHEN** an administrator changes a server to an egg with a required variable whose default is blank
- **THEN** the change fails with a validation error naming the variable

### Requirement: Container dialog edits egg variables

The container creation dialog SHALL show the selected egg's user-viewable, user-editable variables and every required variable, and SHALL send their values with the create request as `egg_variables`.

#### Scenario: Container dialog shows egg variables

- **WHEN** the user picks an egg in the container creation dialog
- **THEN** the dialog shows that egg's user-viewable, user-editable variables and required variables, and sends the entered values as `egg_variables`

#### Scenario: Required hidden variable is still fillable

- **WHEN** an egg marks a required variable with a blank default as not user-viewable or not user-editable
- **THEN** the container dialog still shows the variable so creation can satisfy its required rule
