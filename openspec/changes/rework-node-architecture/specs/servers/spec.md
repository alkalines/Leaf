# Spec Delta

## ADDED Requirements

### Requirement: Server deletion reconciliation

The panel SHALL delete a server through the node agent naming the server's kind, and SHALL treat an instance the node reports as already absent as a successful node deletion. A normal deletion SHALL fail when the node returns another error; a force deletion SHALL remove the server record and report the node error in `node_error`. While deletion is in progress the server SHALL report the `deleting` state.

#### Scenario: Delete names the server kind

- **WHEN** the panel deletes a VM, container, or game server
- **THEN** the node agent receives the server's kind with the delete request

#### Scenario: Already deleted node instance is reconciled

- **WHEN** the node reports the server's instance as already absent during deletion
- **THEN** the deletion succeeds, the per-instance network and firewall state are removed, and the server record is removed

#### Scenario: Force delete reports the node error

- **WHEN** an administrator force-deletes a server whose node returns an error
- **THEN** the server record is removed and the response reports the node error in `node_error`

#### Scenario: Deleting server reports the deleting state

- **WHEN** a server deletion is in progress
- **THEN** the server reports the `deleting` state until deletion finishes
