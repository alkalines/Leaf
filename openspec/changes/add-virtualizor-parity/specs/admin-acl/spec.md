# Spec Delta

## Purpose

Fine-grained permissions for administrators beyond the single admin flag.

## ADDED Requirements

### Requirement: ACL management
An administrator with ACL permission SHALL create, edit, and delete ACLs, each with a name and a set of resource permissions (servers, users, nodes, plans, media, IP pools, DNS, VPC, firewall, backups, monitoring, logs, settings). An ACL SHALL be assignable to administrator accounts.

#### Scenario: Create ACL
- **WHEN** an administrator creates an ACL granting server and monitoring permissions
- **THEN** it appears and can be assigned

#### Scenario: Delete ACL in use refused
- **WHEN** an administrator deletes an ACL assigned to an account
- **THEN** the response is 409

### Requirement: Permission enforcement
Every administrative operation SHALL be authorized against the actor's ACL. An operation whose resource is not granted SHALL be refused with 403. The root administrator SHALL bypass ACLs and SHALL manage ACLs themselves.

#### Scenario: Limited admin refused
- **WHEN** an administrator without media permission edits a template
- **THEN** the response is 403

#### Scenario: Root admin bypass
- **WHEN** the root administrator performs any operation
- **THEN** no ACL refusal applies

### Requirement: ACL visibility
An administrator SHALL see their own permissions in the interface, and controls for ungranted resources SHALL be hidden or disabled with the server-side refusal enforced regardless.

#### Scenario: Menu reflects permissions
- **WHEN** an administrator without DNS permission opens the panel
- **THEN** the DNS section is not offered
