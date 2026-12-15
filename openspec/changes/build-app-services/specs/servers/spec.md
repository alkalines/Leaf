# Spec Delta

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## ADDED Requirements

### Requirement: Only the owner or an admin may act on a server
Reading, changing, powering, or deleting a server SHALL be allowed only to its owner or to an administrator. Any other user is refused.

#### Scenario: Owner reads their server
- **WHEN** the owner asks for their server
- **THEN** the server is returned

#### Scenario: Stranger refused
- **WHEN** a user who is neither the owner nor an administrator asks for the server
- **THEN** the request is refused as if the server did not exist

### Requirement: A server needs a live node
Creating a server SHALL require choosing a node that is online. A request naming an offline or unknown node SHALL be rejected.

#### Scenario: Online node accepted
- **WHEN** a server is created on an online node
- **THEN** the request is accepted and provisioning starts

#### Scenario: Offline node rejected
- **WHEN** a server is created naming an offline node
- **THEN** the request is rejected with a conflict
