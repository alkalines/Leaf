# panel-installer Specification

## Purpose

A first-run web installer that configures a fresh panel and creates the first administrator.

## Requirements

### Requirement: Installer availability
The installer SHALL be reachable only while the panel is not yet installed. Once installed, installer routes SHALL answer 404 and panel routes SHALL work. The installer SHALL be unavailable in demo mode.

#### Scenario: Installer available on fresh install
- **WHEN** the panel is not installed and a browser opens the installer
- **THEN** the requirements step appears

#### Scenario: Installer gone after install
- **WHEN** the panel is installed and a browser opens the installer
- **THEN** the response is 404

### Requirement: Installer steps
The installer SHALL walk through requirements, environment, database, initial content selection, cache, queue, and session configuration, validating each step before advancing, and SHALL offer a language choice. Failing requirements SHALL list what is missing and block advancing. The initial content step SHALL allow choosing eggs from the catalog to install, grouped by category.

#### Scenario: Missing requirement blocks
- **WHEN** a required runtime check fails
- **THEN** the step lists the missing requirement and advancing is refused

#### Scenario: Database step validates connection
- **WHEN** the installer is given reachable database credentials
- **THEN** the step accepts them and advances

#### Scenario: Invalid database credentials
- **WHEN** the database connection fails
- **THEN** the step shows the failure and does not advance

#### Scenario: Egg selected
- **WHEN** the installer offers the egg catalog and an egg is chosen
- **THEN** the chosen egg is installed after completion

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
