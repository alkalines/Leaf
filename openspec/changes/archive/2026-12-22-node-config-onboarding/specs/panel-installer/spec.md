# Spec Delta

## MODIFIED Requirements

### Requirement: Installer completion

Completing the installer SHALL write the environment configuration, run migrations, create the first Root Admin account, mark the panel installed only after every step succeeds, and start installing the selected eggs. A failure before the final step SHALL leave the panel uninstalled so the installer can run again. The installer SHALL NOT create any nodes, IP groups, storage pools, or allocations.

#### Scenario: Install completes

- **WHEN** every step succeeds and the first administrator is submitted
- **THEN** the panel is marked installed and the administrator can log in

#### Scenario: Install leaves configuration to the administrator

- **WHEN** the installer completes
- **THEN** the panel has no nodes, IP groups, storage pools, or allocations

#### Scenario: Failure leaves panel uninstalled

- **WHEN** a migration fails during completion
- **THEN** the panel remains uninstalled and the installer can be retried
