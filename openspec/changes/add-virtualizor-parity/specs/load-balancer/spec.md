# Spec Delta

## Purpose

Distributing traffic across a pool of servers with HAProxy.

## ADDED Requirements

### Requirement: Load balancer management
An administrator SHALL create, list, edit, and delete load balancers, each with a name, listen address and port, mode (TCP layer 4 or HTTP/HTTPS layer 7), algorithm, and health check settings. A load balancer SHALL run as a dedicated instance managed by the panel.

#### Scenario: Create load balancer
- **WHEN** an administrator creates an HTTP load balancer on port 443
- **THEN** it appears with its configuration and is provisioned

#### Scenario: Delete load balancer
- **WHEN** an administrator deletes a load balancer
- **THEN** it is removed together with its members unless member deletion is requested

### Requirement: Member servers
An administrator SHALL add and remove servers as members of a load balancer, each with a target port and weight. A member server SHALL NOT be a load balancer itself. Removing a member SHALL reconfigure the balancer.

#### Scenario: Add member
- **WHEN** an administrator adds a server as a member on port 8080
- **THEN** the balancer's configuration includes the member

#### Scenario: Load balancer as member refused
- **WHEN** an administrator adds another load balancer as a member
- **THEN** the response is 422

### Requirement: SSL termination
An administrator SHALL attach SSL certificates to an HTTPS load balancer, each with its private key and chain, and SHALL manage them. Private keys SHALL be stored encrypted and never returned by reads.

#### Scenario: Attach certificate
- **WHEN** an administrator attaches a certificate to an HTTPS balancer
- **THEN** the balancer terminates TLS with it and reads omit the private key

### Requirement: Statistics and health
A load balancer SHALL report live traffic statistics and member health. Unhealthy members SHALL be marked down and traffic SHALL route only to healthy members until they recover.

#### Scenario: Stats reported
- **WHEN** an administrator opens a balancer's statistics
- **THEN** request rates and member status appear

#### Scenario: Unhealthy member skipped
- **WHEN** a member fails its health check
- **THEN** it is marked down and receives no traffic until it passes again
