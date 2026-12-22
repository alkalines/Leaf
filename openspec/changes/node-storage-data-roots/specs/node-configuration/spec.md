## MODIFIED Requirements

### Requirement: Multiple data roots

The node config SHALL define named data roots with purposes (volumes, backups, archives, temp, media), each with a path and optional reserve. The panel SHALL derive the roots from the node's storage path. The node SHALL create the root directories on apply, SHALL report root health, capacity, and writability, and SHALL reject a root outside its storage path.

#### Scenario: Multiple roots configured

- **WHEN** the panel configures separate volumes and backups roots
- **THEN** the node exposes both and uses each for its purpose

#### Scenario: Roots derived from the node storage path

- **WHEN** an administrator sets a node's storage path to `/srv/leaf`
- **THEN** the node receives volumes, backups, archives, temp, and media roots under `/srv/leaf` and reports their health

#### Scenario: Root outside the storage path rejected

- **WHEN** a desired document names a data root outside the node's storage path
- **THEN** the node rejects the document and names the root

#### Scenario: Root directories created on apply

- **WHEN** the node applies a desired document whose data root directories do not exist yet
- **THEN** the node creates them and reports them writable

#### Scenario: Placement on an unknown or unhealthy root rejected

- **WHEN** a workload is placed on a root that is absent, full, or read-only
- **THEN** the panel rejects the placement and names the root

#### Scenario: Root health reported

- **WHEN** a configured root becomes missing, read-only, or full
- **THEN** the node reports it unavailable and the panel stops new placement on it

#### Scenario: Migration between roots

- **WHEN** a workload moves from one root to another
- **THEN** the node reports progress and commits the new placement only after verification
