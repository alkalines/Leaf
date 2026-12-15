# Spec Delta

## Purpose

Filtering network traffic to servers with reusable rule sets and node-level policies.

## ADDED Requirements

### Requirement: Firewall plans
An administrator SHALL manage administrator firewall plans and end-user firewall plans. A plan SHALL carry a name and an ordered list of rules with action (allow or deny), protocol, source, destination, and port range. A plan in use by a server SHALL NOT be deleted.

#### Scenario: Create firewall plan
- **WHEN** an administrator creates a plan with an allow rule on port 22
- **THEN** the plan appears with the rule

#### Scenario: Delete plan in use refused
- **WHEN** an administrator deletes a plan assigned to a server
- **THEN** the response is 409

### Requirement: Apply firewall to server
An administrator SHALL apply an administrator firewall plan to a server, and a user SHALL apply an end-user firewall plan. Applying SHALL push the rules to the node. Removing SHALL clear the rules.

#### Scenario: Apply plan
- **WHEN** an administrator applies a firewall plan to a server
- **THEN** the node receives the rules and the server reports the plan

#### Scenario: End-user plan only by user
- **WHEN** a user tries to apply an administrator firewall plan
- **THEN** the response is 403

### Requirement: Server firewall
An administrator SHALL view and manage server-level firewall rules on a node and SHALL enable or disable the node's firewall. Rules SHALL support bulk application to multiple servers.

#### Scenario: View node rules
- **WHEN** an administrator opens the server firewall
- **THEN** the node's current rules appear

#### Scenario: Bulk apply
- **WHEN** an administrator applies rules to several servers
- **THEN** each server reports the applied rules

### Requirement: CSF and native firewall
Where the node runs CSF or a native firewall, the panel SHALL expose its status and allow enabling, disabling, and reloading it. Unsupported nodes SHALL report the firewall as unavailable.

#### Scenario: CSF status read
- **WHEN** an administrator opens CSF on a node running CSF
- **THEN** its status and controls appear

#### Scenario: Unsupported node
- **WHEN** an administrator opens CSF on a node without CSF
- **THEN** the panel reports it as unavailable
