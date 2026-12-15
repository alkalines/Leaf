# Spec Delta

## Purpose

Domain name management for server addresses: PowerDNS servers, zones, records, and domain forwarding.

## ADDED Requirements

### Requirement: PowerDNS servers
An administrator SHALL register PowerDNS servers with an address, credentials, and master or slave role, and SHALL test connectivity. Credentials SHALL be stored encrypted and never returned by reads.

#### Scenario: Register DNS server
- **WHEN** an administrator adds a PowerDNS server
- **THEN** the server appears with its address and role, and reads omit the API key

#### Scenario: Connectivity test
- **WHEN** an administrator tests a DNS server
- **THEN** the result reports whether the server is reachable and authenticated

### Requirement: DNS zones and records
An administrator and, where permitted, a user SHALL manage DNS zones and records on the configured servers. A zone SHALL carry a domain name and records of type A, AAAA, CNAME, MX, TXT, and PTR. Creating a record SHALL validate the record type and value.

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
An administrator SHALL manage DNS plans defining the number of zones, records, and record types a user may create. A user exceeding the plan limits SHALL be refused.

#### Scenario: Zone limit reached
- **WHEN** a user creates a zone beyond the DNS plan limit
- **THEN** the response is 409

### Requirement: Reverse DNS zones
The panel SHALL create and manage reverse zones for IP pools when reverse DNS is enabled and SHALL keep PTR records in sync with server IP assignments.

#### Scenario: Reverse zone created
- **WHEN** reverse DNS is enabled for an IP pool
- **THEN** a reverse zone exists for the pool's network

### Requirement: Domain forwarding
An administrator or the owner SHALL forward a domain to a server's IP and port. Forwarding SHALL support HTTP and HTTPS and SHALL be removable. A forwarding entry SHALL record the domain, target, and creation time.

#### Scenario: Add forwarding
- **WHEN** the owner forwards a domain to a server port
- **THEN** the forwarding entry appears and resolves to the server

#### Scenario: Remove forwarding
- **WHEN** the owner removes a forwarding entry
- **THEN** the entry is gone and the domain no longer resolves to the server
