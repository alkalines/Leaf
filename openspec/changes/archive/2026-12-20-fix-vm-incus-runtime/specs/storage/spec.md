# Spec Delta

## ADDED Requirements

### Requirement: VM root disk listing

The Volumes & Disks page SHALL show a server's root disk for an Incus-backed VM when no recorded disk rows exist, using the server's recorded disk size.

#### Scenario: VM root disk appears

- **WHEN** an administrator opens Volumes & Disks for an Incus VM with no recorded disk rows
- **THEN** a root disk row appears with the server's pool, size, and format
