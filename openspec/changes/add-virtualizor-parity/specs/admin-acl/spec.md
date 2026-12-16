# Spec Delta

## Purpose

Fine-grained permissions for administrators beyond the single admin flag, expressed as per-action grants.

## ADDED Requirements

### Requirement: ACL management
An administrator with ACL permission SHALL create, edit, and delete ACLs, each with a unique name and a set of action grants (for example server create, edit, delete, rebuild, migrate, IP pool, plan, user, storage, volume, VPC, firewall plan, configuration, and API credential actions). An ACL SHALL be assignable to administrator accounts.

#### Scenario: Create ACL
- **WHEN** an administrator creates an ACL granting server and monitoring actions
- **THEN** it appears and can be assigned

#### Scenario: Duplicate ACL name refused
- **WHEN** an administrator creates an ACL with a name already in use
- **THEN** the response is 409

#### Scenario: Delete ACL in use refused
- **WHEN** an administrator deletes an ACL assigned to an account
- **THEN** the response is 409

### Requirement: Permission enforcement
Every administrative operation SHALL be authorized against the actor's ACL action grant. An operation whose action is not granted SHALL be refused with 403. The root administrator SHALL bypass ACLs and SHALL manage ACLs themselves.

#### Scenario: Limited admin refused
- **WHEN** an administrator without the template action edits a template
- **THEN** the response is 403

#### Scenario: Root admin bypass
- **WHEN** the root administrator performs any operation
- **THEN** no ACL refusal applies

### Requirement: ACL visibility
An administrator SHALL see their own permissions in the interface, and controls for ungranted actions SHALL be hidden or disabled with the server-side refusal enforced regardless.

#### Scenario: Menu reflects permissions
- **WHEN** an administrator without DNS permission opens the panel
- **THEN** the DNS section is not offered
