# DNS Specification

## Purpose

Domain name management for server addresses: PowerDNS servers, zones, records, and domain forwarding.

## Requirements

### Requirement: PowerDNS servers
An administrator SHALL register PowerDNS servers with a name, address, database credentials, and port, and SHALL test connectivity. Credentials SHALL be stored encrypted and never returned by reads. A missing name, address, port, username, password, or database SHALL be rejected with 422, and an invalid IP address SHALL be rejected with 422.

#### Scenario: Register DNS server
- **WHEN** an administrator adds a PowerDNS server
- **THEN** the server appears with its address and role, and reads omit the API key

#### Scenario: Connectivity test
- **WHEN** an administrator tests a DNS server
- **THEN** the result reports whether the server is reachable and authenticated

#### Scenario: Invalid DNS server address rejected
- **WHEN** an administrator submits a PowerDNS server with an invalid IP address
- **THEN** the response is 422

#### Scenario: Missing PowerDNS fields rejected
- **WHEN** an administrator submits a PowerDNS server without credentials or port
- **THEN** the response is 422

### Requirement: DNS zones and records
An administrator and, where permitted, a user SHALL manage DNS zones and records on the configured servers. A zone SHALL carry a domain name and records of type A, AAAA, CNAME, MX, TXT, NS, and SRV. Creating a record SHALL validate the record type and value. A zone SHALL NOT exceed the domain limit of its plan.

#### Scenario: Create zone
- **WHEN** an administrator creates a DNS zone for a domain
- **THEN** the zone appears with its SOA and NS records

#### Scenario: Add A record
- **WHEN** the owner adds an A record pointing at a server IP
- **THEN** the record appears in the zone and is pushed to the DNS server

#### Scenario: Invalid record rejected
- **WHEN** a record is submitted with an invalid value for its type
- **THEN** the response is 422

### Requirement: DNS plans
An administrator SHALL manage DNS plans defining the DNS server, the number of zones, records per domain, and default TTL. A user exceeding the plan limits SHALL be refused.

#### Scenario: Zone limit reached
- **WHEN** a user creates a zone beyond the DNS plan limit
- **THEN** the response is 409

#### Scenario: Missing plan fields rejected
- **WHEN** an administrator creates a DNS plan without a name, server, limits, or TTL
- **THEN** the response is 422

#### Scenario: No DNS server available refused
- **WHEN** an administrator creates a DNS plan while no PowerDNS server is registered
- **THEN** the response is 409

### Requirement: Reverse DNS zones
The panel SHALL create and manage reverse zones for IP pools when reverse DNS is enabled and SHALL keep PTR records in sync with server IP assignments.

#### Scenario: Reverse zone created
- **WHEN** reverse DNS is enabled for an IP pool
- **THEN** a reverse zone exists for the pool's network

### Requirement: Domain forwarding
An administrator or the owner SHALL forward a domain to a server's IP and port. Forwarding SHALL support HTTP and HTTPS and SHALL be removable. A forwarding entry SHALL record the domain, target, and creation time. A duplicate domain and port on the same node SHALL be refused.

#### Scenario: Add forwarding
- **WHEN** the owner forwards a domain to a server port
- **THEN** the forwarding entry appears and resolves to the server

#### Scenario: Duplicate forwarding refused
- **WHEN** the owner adds a forwarding entry whose domain and port already exist on the node
- **THEN** the response is 409

#### Scenario: Remove forwarding
- **WHEN** the owner removes a forwarding entry
- **THEN** the entry is gone and the domain no longer resolves to the server
