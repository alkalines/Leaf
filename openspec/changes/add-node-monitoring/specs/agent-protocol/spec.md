# Spec Delta

## ADDED Requirements

### Requirement: Node metrics over the protocol
The `NodeAgent` service SHALL expose a metrics collection call returning one normalized batch: observation time, exporter availability with version and error, node samples, and per-instance samples keyed by provider id. Each sample SHALL carry family, labels, value, and gauge or counter kind. The call SHALL use mTLS, report an unavailable exporter in status without fabricated samples, and be supported by a deterministic mock batch.

#### Scenario: Metrics batch returned
- **WHEN** the panel calls metrics collection on a connected agent
- **THEN** the agent answers with the observation time, exporter status, node samples, and per-instance samples

#### Scenario: Per-instance samples keyed by provider id
- **WHEN** the node runs instances and the panel calls metrics collection
- **THEN** each instance's samples are grouped under that instance's provider id

#### Scenario: Exporter unavailable reported
- **WHEN** the node agent cannot reach node_exporter
- **THEN** the batch reports the exporter unavailable with the reason and carries no fabricated samples

#### Scenario: mTLS applies to metrics collection
- **WHEN** a client without a valid certificate attempts metrics collection
- **THEN** the connection is rejected before the call is answered

#### Scenario: Mock metrics batch
- **WHEN** the panel calls metrics collection against the mock agent
- **THEN** it receives a deterministic batch with node and instance samples
