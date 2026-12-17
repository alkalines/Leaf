# Recipes Specification

## Purpose

Post-installation scripts and extension points that customize provisioning and panel behavior.

## Requirements

### Requirement: Recipe management
An administrator SHALL create, edit, and delete recipes with a unique name, description, logo, shell type (sh, bash, ksh, or zsh), admin-only flag, and a script. The script SHALL be validated for non-empty content and stored with a shebang matching the selected shell. A recipe SHALL be selectable for execution on servers whose OS matches its supported list.

#### Scenario: Create recipe
- **WHEN** an administrator creates a recipe with a script and shell type
- **THEN** the recipe appears and is executable on matching servers

#### Scenario: Empty script rejected
- **WHEN** a recipe is saved with an empty script
- **THEN** the response is 422

#### Scenario: Invalid shell rejected
- **WHEN** a recipe is saved with a shell outside the supported list
- **THEN** the response is 422

#### Scenario: Duplicate recipe name refused
- **WHEN** an administrator creates a recipe with an existing name
- **THEN** the response is 409

### Requirement: Recipe execution
A user with recipe permission or an administrator SHALL execute a recipe on a server. Execution SHALL run as a task, SHALL stream output into the task log, and SHALL record success or failure with the output.

#### Scenario: Execute recipe
- **WHEN** the owner executes a recipe on a running server
- **THEN** the script runs, its output is captured, and the task succeeds

#### Scenario: Recipe failure captured
- **WHEN** the script exits non-zero
- **THEN** the task fails with the script's output

#### Scenario: OS mismatch refused
- **WHEN** a recipe is executed on a server whose OS it does not support
- **THEN** the response is 422

### Requirement: Extension hooks
The panel SHALL expose these extension points as the complete supported set: server create, edit, delete, start, stop, suspend, unsuspend, and template create; user create; email send; server select; IP randomize; bandwidth check; console open; firewall apply; backup start and finish; VNC session start; node register; backup restore; upgrade; theme render; stats cron; hypervisor list. Extensions SHALL run at their point, and filters SHALL modify the values flowing through them.

#### Scenario: Hook runs after creation
- **WHEN** a server is created with an extension registered at the after-create point
- **THEN** the extension runs with the new server's values

#### Scenario: Filter modifies values
- **WHEN** a filter extension changes the server values before creation
- **THEN** the server is created with the modified values

#### Scenario: Console hook fires
- **WHEN** a console session opens with an extension registered at the console-open point
- **THEN** the extension runs with the server's values
