# Spec Delta

## ADDED Requirements

### Requirement: Firewall state reported by the node

The node SHALL report its firewall state in the status snapshot: for each instance whether filtering is enabled or bypassed, its public addresses, its forwarded public ports, the rules it applied, and its active dynamic mappings. The panel SHALL show the state the node reports rather than the rules it last sent.

#### Scenario: Instance firewall state in the snapshot

- **WHEN** the panel reads a node's status
- **THEN** each instance's firewall state, public addresses, forwarded ports, applied rules, and active mappings appear

#### Scenario: Expired mapping disappears

- **WHEN** a dynamic mapping's lease expires
- **THEN** the next snapshot omits that mapping

#### Scenario: Unavailable firewall reported

- **WHEN** the node has no usable `nft`
- **THEN** the snapshot reports the instance firewall unavailable with the reason

### Requirement: Node firewall owns public ports for every instance kind

The node firewall SHALL own an instance's public ports for every instance kind, including game containers. A game container SHALL run on its private bridge only and SHALL NOT publish host ports through Docker; its allocation ports SHALL be forwarded by the node firewall from its public address to its private address, with egress source-NATed to the public address.

#### Scenario: Game allocation forwarded through the firewall

- **WHEN** a game server has a TCP allocation on a public address
- **THEN** the node firewall forwards that public port to the container's private address and the container receives the connection

#### Scenario: Game container has no Docker host port bindings

- **WHEN** a game container is created with the node firewall owning ports
- **THEN** the container has no Docker host port mapping and is reachable only through the firewall

#### Scenario: Game egress uses the allocation address

- **WHEN** a game container sends traffic to an external address
- **THEN** the node firewall source-NATs it to the server's public address and the reply returns to the container

#### Scenario: LAN host sees the public address

- **WHEN** a game container connects to a host on the uplink's LAN
- **THEN** the node source-NATs the connection to the instance's public address and the LAN host sees that address as the source

### Requirement: Allocations and rules in the firewall

An allocation SHALL be what opens a port for a game container, a plan rule SHALL add or restrict ports, and removing an allocation SHALL remove its forwarding. Unlisted ports SHALL stay denied while the instance's firewall is enabled.

#### Scenario: Unlisted port denied

- **WHEN** a game server's firewall is enabled and a client connects to a port that is not an allocation and has no allow rule
- **THEN** the node firewall drops the connection

#### Scenario: Allocation removed closes its port

- **WHEN** an administrator releases a game server's allocation
- **THEN** the node firewall removes that port's forwarding and the port no longer reaches the container

#### Scenario: Public address must reach the node

- **WHEN** an instance's public address is routed to the node or assigned to a host interface
- **THEN** the node firewall forwards its allowed ports to the instance and drops new traffic to the address that no forwarding entry matched, so host services are not reached on it

## MODIFIED Requirements

### Requirement: Apply firewall to server

An administrator SHALL apply an administrator firewall plan to a server, and a user SHALL apply an end-user firewall plan. Applying SHALL push the rules and the server's public ports to the node through the control endpoint and the server SHALL report the state the node reports for it. Removing SHALL clear the rules. A user SHALL NOT apply an administrator plan.

#### Scenario: Apply plan

- **WHEN** an administrator applies a firewall plan to a server
- **THEN** the node receives the rules, applies them, and the server reports the plan and the node's firewall state

#### Scenario: End-user plan only by user

- **WHEN** a user tries to apply an administrator firewall plan
- **THEN** the response is 403
