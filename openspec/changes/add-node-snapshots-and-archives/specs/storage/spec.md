# Spec Delta

## ADDED Requirements

### Requirement: Archive storage

An archive SHALL live in a storage location whose purpose is archive, or on an S3-compatible host, and its storage location, path, or object key SHALL be recorded with it. An archive SHALL NOT be stored on an instance's disk pool. A location whose purpose is not archive SHALL be refused for an archive.

#### Scenario: Archive stored on an archive location

- **WHEN** an administrator exports an archive into an archive location
- **THEN** the archive's file lives under that location and its location and path are recorded

#### Scenario: Archive stored on an S3 host

- **WHEN** an administrator exports an archive to an S3-compatible host
- **THEN** the archive's object key is recorded and no file is written to a node location

#### Scenario: Wrong location purpose refused

- **WHEN** an administrator exports an archive into a location whose purpose is instance disks
- **THEN** the export is refused with a validation error
