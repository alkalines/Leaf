# Spec Delta

## ADDED Requirements

### Requirement: Incus VM directory listings

The Files page SHALL list directories for an Incus-backed VM from the node's Incus file API, including entries returned inside Incus' JSON response envelope.

#### Scenario: List a VM root directory

- **WHEN** the owner opens Files for a running Incus VM
- **THEN** the root directory entries appear with their names, kinds, sizes, and permissions instead of a provider error
