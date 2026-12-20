# Spec Delta

## MODIFIED Requirements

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
