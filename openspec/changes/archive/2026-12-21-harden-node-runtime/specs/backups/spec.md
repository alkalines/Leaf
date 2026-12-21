# Spec Delta

## ADDED Requirements

### Requirement: Backup storage access without node credentials

The node SHALL NOT hold long-lived backup host credentials. The panel SHALL provide object-scoped presigned URLs or short-lived scoped credentials for each backup upload or download, and SHALL control completion and deletion.

#### Scenario: Presigned upload URL issued

- **WHEN** a node uploads a backup part to an S3-compatible host
- **THEN** the panel provides an object-scoped presigned URL or short-lived scoped credential

#### Scenario: Node holds no S3 secret

- **WHEN** the node's configuration, state, and environment are inspected
- **THEN** no long-lived backup host access key or secret is present

#### Scenario: Expired upload URL refused

- **WHEN** a node uses a backup upload URL after its expiry
- **THEN** the storage host refuses it

#### Scenario: Panel controls completion

- **WHEN** the node reports a backup upload complete
- **THEN** the panel finalizes the backup and is the only side that marks it successful or deletes it

### Requirement: Streamed backup transfer through the node tunnel

Backup archives SHALL stream in bounded chunks through the node tunnel with progress, checksum, cancellation, and no whole-archive JSON payload.

#### Scenario: Backup downloads in chunks

- **WHEN** a user downloads a backup
- **THEN** the archive streams in bounded chunks through the panel tunnel

#### Scenario: Cancellation stops the download

- **WHEN** the client cancels a backup download
- **THEN** the panel cancels the stream and the node stops reading the archive

#### Scenario: Checksum mismatch fails the backup

- **WHEN** the archive checksum does not match the reported value
- **THEN** the backup is marked failed and the partial archive is not committed

#### Scenario: No base64 archive in JSON

- **WHEN** a backup archive travels to or from a node
- **THEN** it uses binary frames rather than a JSON byte field
