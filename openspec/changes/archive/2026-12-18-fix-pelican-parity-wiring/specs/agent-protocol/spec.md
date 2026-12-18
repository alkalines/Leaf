## MODIFIED Requirements

### Requirement: Backup operations over the protocol
The agent SHALL expose backup creation, deletion, and restore for an instance, reporting completion asynchronously with status, size, checksum, and the storage location. A backup host of node-local or S3-compatible kind SHALL be selectable per request. The agent SHALL report progress and failure with the reason.

#### Scenario: Backup created
- **WHEN** the panel requests a backup and the agent completes it
- **THEN** the agent reports success with size and checksum

#### Scenario: Backup fails
- **WHEN** the agent cannot archive the instance
- **THEN** it reports failure with the reason

#### Scenario: Restore runs
- **WHEN** the panel requests restoring a backup with truncate
- **THEN** the agent restores the archive and reports the outcome
