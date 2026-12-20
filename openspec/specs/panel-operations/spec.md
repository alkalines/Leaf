# Panel Operations Specification

## Purpose

Operating the panel itself: identity, updates, maintenance, services, certificates, and support access.

## Requirements

### Requirement: Panel identity and information
An administrator SHALL change the panel's hostname and SHALL read server information (OS, CPU, memory, disk, services, versions of the panel, agent, and node software).

#### Scenario: Hostname changed
- **WHEN** an administrator changes the panel hostname
- **THEN** the reported hostname updates

#### Scenario: Server information read
- **WHEN** an administrator opens server information
- **THEN** OS, hardware, and software versions appear

### Requirement: Updates
The panel SHALL check for updates and an administrator SHALL apply them. An update SHALL run as a maintenance flow: preflight check, download, apply, and report status, with the panel refusing other operations during the update. Every update package SHALL be signature-verified before it is applied, and an update whose signature does not verify SHALL be refused.

#### Scenario: Update applied
- **WHEN** an administrator applies an available update
- **THEN** the version advances and the status reports success

#### Scenario: Update blocks operations
- **WHEN** an update is running
- **THEN** configuration changes are refused with 409

#### Scenario: Unsigned or forged update refused
- **WHEN** an update package fails signature verification
- **THEN** the update is refused and the panel stays on its current version

### Requirement: Maintenance mode
An administrator SHALL enable and disable maintenance mode, which shows a maintenance notice to non-administrators and refuses their write operations with 503 while admins retain full access.

#### Scenario: Maintenance blocks users
- **WHEN** maintenance mode is on and a user creates a server
- **THEN** the response is 503 with a maintenance notice

#### Scenario: Admins unaffected
- **WHEN** maintenance mode is on
- **THEN** administrator operations continue normally

### Requirement: Service restart and kernel configuration
An administrator SHALL restart panel services and SHALL read and edit the kernel configuration of nodes where supported, recording each change in the admin log.

#### Scenario: Services restarted
- **WHEN** an administrator restarts the panel services
- **THEN** the services restart and the operation is logged

### Requirement: SSL certificates
An administrator SHALL install SSL certificates for the panel, create self-signed or Let's Encrypt certificates, and manage them. Private keys SHALL be stored encrypted and never returned by reads.

#### Scenario: Certificate installed
- **WHEN** an administrator installs a certificate and key
- **THEN** the panel serves TLS with it and reads omit the key

#### Scenario: Let's Encrypt issued
- **WHEN** an administrator requests a Let's Encrypt certificate for the panel's domain
- **THEN** it is issued, installed, and its expiry is reported

### Requirement: Support access and database tools
An administrator SHALL grant timed support access to the panel and SHALL revoke it. An administrator SHALL back up, restore, and repair the panel database and SHALL access phpMyAdmin where deployed. Each operation SHALL be recorded in the admin log.

#### Scenario: Support access granted
- **WHEN** an administrator grants support access for one hour
- **THEN** the support identity can access the panel until the grant expires

#### Scenario: Support access revoked
- **WHEN** an administrator revokes support access
- **THEN** the support identity can no longer access the panel

#### Scenario: Support session ends on revocation
- **WHEN** an active support session calls an authenticated endpoint after the grant is revoked
- **THEN** the response is 401 and the session is cleared

#### Scenario: Database repaired
- **WHEN** an administrator runs a database repair
- **THEN** the repair runs and its result is reported

### Requirement: Universal search
The panel SHALL offer a single search across servers, users, nodes, templates, ISOs, IP pools, and IPs, restricted to records the searching actor may see. IP pools and IPs SHALL appear only to administrators.

#### Scenario: Search finds own server
- **WHEN** a user searches part of a server name
- **THEN** their matching servers appear

#### Scenario: Search respects visibility
- **WHEN** a user searches a server they do not own
- **THEN** it does not appear in the results

#### Scenario: Search finds IP pools for administrators
- **WHEN** an administrator searches part of an IP pool name
- **THEN** the matching IP pool appears with kind `ip-pool`, and a non-administrator search returns no IP pool hit

### Requirement: Multi-virtualization settings
An administrator SHALL configure which virtualization kinds each node serves, and a node SHALL accept creation only for its configured kinds.

#### Scenario: Kinds configured
- **WHEN** an administrator enables VM and container kinds on a node
- **THEN** server creation on it offers exactly those kinds

### Requirement: License information
An administrator SHALL read the panel's license state, including its validity, expiry, and any limits it reports. An invalid or expired license SHALL appear in the panel with a warning and SHALL NOT silently disable the panel.

#### Scenario: Valid license read
- **WHEN** an administrator opens license information
- **THEN** the state shows valid with its expiry

#### Scenario: Expired license warned
- **WHEN** the license has expired
- **THEN** the panel shows a warning with the expiry date

### Requirement: Cloud setup
An administrator SHALL configure the cloud setup wizard, which defines the cloud region name, the node group serving it, and the default templates for that region. Cloud setup SHALL record its configuration and expose it to server creation.

#### Scenario: Cloud setup saved
- **WHEN** an administrator completes the cloud setup wizard
- **THEN** the region and default templates are saved and used for new servers in it
