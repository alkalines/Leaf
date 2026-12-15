# Spec Delta

## ADDED Requirements

### Requirement: File operations over the protocol
The agent service SHALL expose per-instance file operations: list a directory, search, read contents, write contents, create a directory, rename, copy, delete, chmod, compress, decompress, and pull a URL. Paths SHALL be resolved inside the instance's root and a path escaping it SHALL be rejected. The agent SHALL report not-found, exists, and not-editable conditions distinctly so the panel can map them to HTTP errors.

#### Scenario: Read and write
- **WHEN** the panel writes contents to a file and reads it back
- **THEN** the read returns the written contents

#### Scenario: Traversal rejected
- **WHEN** the panel requests a path escaping the instance root
- **THEN** the agent rejects the request with an invalid-path error

#### Scenario: Missing file
- **WHEN** the panel reads a file that does not exist
- **THEN** the agent answers not found

### Requirement: Signed file transfers
The agent SHALL issue short-lived signed URLs for downloading and uploading files directly to the node, scoped to one instance, one path, and one action. An expired, altered, or reused-for-another-action URL SHALL be rejected.

#### Scenario: Download URL works
- **WHEN** a client fetches a signed download URL before expiry
- **THEN** the file's bytes are returned

#### Scenario: Expired URL rejected
- **WHEN** the URL is used after expiry
- **THEN** the node refuses the request

#### Scenario: Wrong action rejected
- **WHEN** an upload URL is used to download
- **THEN** the node refuses the request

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

### Requirement: Configuration and install operations
The agent SHALL accept a full instance configuration update (resources, environment, startup, image, allocations, mounts) and apply it to the running instance, and SHALL run an instance's install script on request. Configuration updates SHALL be idempotent.

#### Scenario: Configuration applied
- **WHEN** the panel updates a server's memory limit and sends the configuration
- **THEN** the agent applies the new limit to the instance

#### Scenario: Idempotent update
- **WHEN** the same configuration is sent twice
- **THEN** the second application succeeds without changing the instance further

#### Scenario: Install script runs
- **WHEN** the panel requests an install for a game server
- **THEN** the agent runs the script in the install container and reports the result

### Requirement: Transfer operations
The agent SHALL export an instance for transfer to another node and import an exported instance on the receiving node, streaming progress and reporting failure with the reason. A transfer credential SHALL be scoped to one instance and SHALL expire.

#### Scenario: Export and import
- **WHEN** a node exports a server and another node imports it
- **THEN** the server exists on the target node with its files and configuration

#### Scenario: Export fails
- **WHEN** the source node cannot export the instance
- **THEN** it reports failure with the reason

#### Scenario: Credential expiry
- **WHEN** an import uses an expired transfer credential
- **THEN** the node refuses the request
