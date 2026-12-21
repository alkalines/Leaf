# Spec Delta

## MODIFIED Requirements

### Requirement: OS rebuild
A user with server rebuild permission or an administrator SHALL rebuild a server from an OS template, resetting the root password and optionally the hostname. Rebuild SHALL be refused while the server is provisioning, deleting, migrating, rescuing, or locked. The server SHALL enter the rebuilding state, the node SHALL reinstall, and the panel SHALL return it to running or error with the reason. Rebuild SHALL obey the reinstall limit and record one reinstall entry.

#### Scenario: Rebuild completes
- **WHEN** the owner rebuilds a running server from an OS template
- **THEN** the server enters the rebuilding state, the node reinstalls the OS, and the server returns to running

#### Scenario: Rebuild stopped VM
- **WHEN** the owner rebuilds a stopped VM from an OS template
- **THEN** the node stops it if needed, reinstalls the OS, starts it to set the root password, and leaves it in its prior state, and the server reports that prior state

#### Scenario: Rebuild from a remote image template
- **WHEN** the owner rebuilds a VM from a template named like `images:ubuntu/24.04` or `ubuntu:24.04`
- **THEN** the node resolves the template to its remote image source and reinstalls it

#### Scenario: Rebuild limit reached
- **WHEN** the server has already reached its reinstall limit
- **THEN** the request is rejected with 409

#### Scenario: Rebuild failure
- **WHEN** the node fails to rebuild the server
- **THEN** the server enters error with the node's reason recorded

#### Scenario: Rebuild while busy refused
- **WHEN** the owner requests a rebuild while the server is migrating
- **THEN** the response is 409

#### Scenario: Rebuild on locked server refused
- **WHEN** the owner requests a rebuild on a locked server
- **THEN** the response is 409

#### Scenario: Rebuild in rescue refused
- **WHEN** the owner requests a rebuild while rescue mode is enabled
- **THEN** the response is 409

#### Scenario: Rebuild requires root password
- **WHEN** the owner requests a rebuild without a root password
- **THEN** the response is 422

#### Scenario: Rebuild hostname validated
- **WHEN** the owner supplies a hostname that is not a valid hostname
- **THEN** the response is 422

#### Scenario: Rebuild password strength enforced
- **WHEN** the owner supplies a root password below the configured strength or missing the Windows complexity rule
- **THEN** the response is 422

#### Scenario: Rebuild records reinstall entry
- **WHEN** a rebuild is accepted
- **THEN** a reinstall entry is recorded for the server and OS
