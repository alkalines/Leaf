# Spec Delta

## RENAMED Requirements

- FROM: `### Requirement: DNS, backup, and firewall plans`
- TO: `### Requirement: DNS and backup plans`

## MODIFIED Requirements

### Requirement: DNS and backup plans
An administrator SHALL manage DNS plans (zone and record limits) and backup plans (count, rotation, frequency, destinations), as described in their capabilities. Firewall plans SHALL NOT exist; node firewalls are configured per node and server firewall rules per server. The plans capability SHALL define the shared rules: unique names, validation of limits, and deletion guards when in use.

#### Scenario: Plan name unique
- **WHEN** an administrator creates a plan with an existing name
- **THEN** the response is 409

#### Scenario: Firewall plans are not managed
- **WHEN** an administrator looks for firewall plan management
- **THEN** no firewall plan endpoint, screen, or plan type is offered
