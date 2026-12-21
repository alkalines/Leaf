# Spec Delta

## MODIFIED Requirements

### Requirement: Provisioning drives a server to running
Requesting a server SHALL create it in the provisioning state, enqueue provisioning work, and drive it through the node's provider: the assigned node is called to create the instance from the selected template or ISO, progress is recorded, the provider id is stored, and the server becomes running on success. On failure the server becomes error with the node's failure message recorded as the reason, without node identifiers or a duplicated status suffix.

#### Scenario: Successful provisioning
- **WHEN** a server is requested with an available template and the node's provider creates the instance
- **THEN** the server ends running with the provider id stored

#### Scenario: Failed provisioning
- **WHEN** the node's provider fails to create the instance
- **THEN** the server ends error with the failure reason recorded

#### Scenario: VM image without Secure Boot support
- **WHEN** a VM is requested from an image that is not signed for UEFI Secure Boot
- **THEN** the node creates it with Secure Boot disabled and the server ends running

#### Scenario: Reason reads as the node's message
- **WHEN** the node reports a provisioning failure with its own message
- **THEN** the recorded reason carries that message without a node id and without a repeated status word
