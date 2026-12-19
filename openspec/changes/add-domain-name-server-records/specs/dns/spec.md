# Spec Delta

## REMOVED Requirements

### Requirement: PowerDNS servers
**Reason**: The panel no longer runs a DNS hosting product or keeps an administrator-managed registry of PowerDNS servers; a single deployment-configured backend publishes only domain name server records and reverse zones.
**Migration**: The first registered PowerDNS server moves into deployment configuration; the DNS server administration screen and routes are removed.

### Requirement: DNS zones and records
**Reason**: Generic zone and record management (A, AAAA, CNAME, MX, TXT, NS, SRV) and plan-based zone limits are removed; domains carry only name server records and IPv4 pools carry only reverse DNS.
**Migration**: Existing zones become domains with their apex NS records preserved; non-NS records are discarded.

### Requirement: DNS plans
**Reason**: The panel no longer limits or sells DNS hosting, so plan-based zone and record limits no longer exist.
**Migration**: Delete DNS plans; zones and records are no longer capped by a plan.

### Requirement: Domain forwarding
**Reason**: Domain forwarding is out of scope for the replacement capability and its administration surface was removed.
**Migration**: Delete forwarding entries; the forwarding routes and screen are removed.

## MODIFIED Requirements

### Requirement: Reverse DNS zones
An administrator SHALL enable or disable reverse DNS for each IPv4 IP pool; IPv6 pools SHALL NOT offer it and SHALL fail with 422. Enabling SHALL create or reuse the pool network's reverse zone with panel nameserver hosts at the apex and publish PTR records for assigned addresses with effective names. Disabling SHALL remove the pool's PTR records, clear its custom names, and delete its unshared zone. A backend failure SHALL leave the pool's state unchanged.

#### Scenario: Reverse zone created
- **WHEN** an administrator enables reverse DNS for an IPv4 pool
- **THEN** a reverse zone for the pool's network exists in the backend with the panel nameserver hosts at its apex

#### Scenario: Enable publishes assigned PTRs
- **WHEN** an administrator enables reverse DNS for a pool that has assigned addresses with effective PTR names
- **THEN** each of those addresses has a PTR record in the reverse zone

#### Scenario: Enable reuses existing zone
- **WHEN** a reverse zone for the pool's network already exists
- **THEN** enabling reverse DNS reuses that zone and adds the pool's PTR records

#### Scenario: Enable refused without nameserver hosts
- **WHEN** an administrator enables reverse DNS while no panel nameserver host is configured
- **THEN** the response is 409 and the pool's reverse DNS stays disabled

#### Scenario: Enable refused without backend
- **WHEN** an administrator enables reverse DNS while no DNS backend is configured
- **THEN** the response is 409 and the pool's reverse DNS stays disabled

#### Scenario: Disable removes PTRs and zone
- **WHEN** an administrator disables reverse DNS for a pool whose reverse zone no other reverse-enabled pool uses
- **THEN** the pool's PTR records and the reverse zone are removed from the backend, custom PTR names in the pool are cleared, and the pool reports reverse DNS disabled

#### Scenario: Disable keeps shared zone
- **WHEN** an administrator disables reverse DNS for a pool that shares its reverse zone with another reverse-enabled pool
- **THEN** only the pool's PTR records are removed and the shared zone remains with the other pool's records

#### Scenario: Backend failure leaves reverse DNS unchanged
- **WHEN** the DNS backend rejects the push while reverse DNS is enabled or disabled
- **THEN** the request fails and the pool's reverse DNS flag and custom PTR names are unchanged

#### Scenario: IPv6 pool has no reverse DNS
- **WHEN** an administrator enables reverse DNS for an IPv6 pool
- **THEN** the response is 422

## ADDED Requirements

### Requirement: Panel nameserver hosts
An administrator SHALL manage panel nameserver hosts, each with a hostname and one or more IPv4 or IPv6 glue addresses. Configured hosts SHALL be the default nameservers of new domains and the apex nameservers of reverse zones. Invalid input SHALL fail with 422; duplicate hostnames and removing a host used by a domain SHALL fail with 409.

#### Scenario: Register nameserver host
- **WHEN** an administrator registers a nameserver host with a hostname and addresses
- **THEN** the host appears with its hostname and addresses

#### Scenario: Invalid host or address rejected
- **WHEN** an administrator submits a nameserver host with an invalid hostname, an invalid address, or no addresses
- **THEN** the response is 422

#### Scenario: Duplicate hostname refused
- **WHEN** an administrator registers a nameserver host whose hostname already exists
- **THEN** the response is 409

#### Scenario: Remove host in use refused
- **WHEN** an administrator removes a nameserver host that a domain lists as a nameserver
- **THEN** the response is 409 and the host remains

#### Scenario: Default nameservers applied to new domain
- **WHEN** an owner creates a domain without specifying nameservers and panel nameserver hosts are configured
- **THEN** the domain receives every configured panel nameserver host as its nameservers

#### Scenario: Reverse zone uses panel nameservers
- **WHEN** reverse DNS is enabled for a pool
- **THEN** the reverse zone's apex NS records name the configured panel nameserver hosts

### Requirement: Domain nameserver records
A domain SHALL be a unique DNS name owned by its creator, or ownerless when an administrator creates it, and SHALL carry a non-empty set of name server records. Owners and administrators SHALL manage domains with the existing `dns` permissions; other users SHALL receive 404. Invalid input SHALL fail with 422, duplicate domain names or nameservers with 409, and missing permission with 403.

#### Scenario: Create domain with custom nameservers
- **WHEN** an owner creates a domain with two out-of-bailiwick nameservers
- **THEN** the domain appears with those nameservers

#### Scenario: Create domain with default nameservers
- **WHEN** an owner creates a domain without nameservers and panel nameserver hosts are configured
- **THEN** the domain appears with every panel nameserver host as its nameservers

#### Scenario: Create without nameservers and no hosts refused
- **WHEN** an owner creates a domain without nameservers while no panel nameserver host is configured
- **THEN** the response is 422

#### Scenario: Duplicate domain name refused
- **WHEN** a user creates a domain whose name another user already owns
- **THEN** the response is 409

#### Scenario: Invalid nameserver hostname refused
- **WHEN** a caller submits a nameserver record with an invalid hostname
- **THEN** the response is 422

#### Scenario: Duplicate nameserver refused
- **WHEN** a caller submits the same nameserver hostname twice, differing only in case or trailing dot
- **THEN** the response is 409

#### Scenario: In-bailiwick nameserver takes panel host glue
- **WHEN** a caller sets an in-bailiwick nameserver that matches a configured panel nameserver host
- **THEN** the nameserver uses that host's addresses as glue

#### Scenario: In-bailiwick nameserver without glue refused
- **WHEN** a caller sets an in-bailiwick nameserver with no supplied glue and no matching panel nameserver host
- **THEN** the response is 422

#### Scenario: In-bailiwick nameserver with supplied glue accepted
- **WHEN** a caller sets an in-bailiwick nameserver with a valid glue address
- **THEN** the nameserver is stored with that glue address

#### Scenario: Out-of-bailiwick glue refused
- **WHEN** a caller sets an out-of-bailiwick nameserver with a glue address
- **THEN** the response is 422

#### Scenario: Replace nameservers
- **WHEN** the owner replaces a domain's nameserver set with a new non-empty set
- **THEN** the domain reports only the new nameservers

#### Scenario: Empty nameserver set refused
- **WHEN** the owner replaces a domain's nameservers with an empty set
- **THEN** the response is 422 and the existing nameservers remain

#### Scenario: Delete domain
- **WHEN** the owner deletes a domain
- **THEN** the domain is gone

#### Scenario: Other user cannot see the domain
- **WHEN** a user who does not own a domain reads, changes, or deletes it
- **THEN** the response is 404

#### Scenario: Missing permission refused
- **WHEN** a signed-in caller without the matching `dns` permission creates or changes a domain
- **THEN** the response is 403

### Requirement: Domain nameserver publishing
Domain create, nameserver replacement, and domain delete SHALL publish the delegation zone to the configured DNS backend before the panel answers. The zone SHALL hold only SOA, apex NS, and in-bailiwick glue records. A missing backend SHALL fail with 409 and a backend failure SHALL leave stored state unchanged.

#### Scenario: Create publishes zone with NS and glue
- **WHEN** an owner creates a domain with an in-bailiwick nameserver that has glue
- **THEN** the backend zone holds the SOA, the apex NS records, and the glue A and AAAA records

#### Scenario: Published zone holds no other record types
- **WHEN** a domain's zone is published
- **THEN** it contains no A, AAAA, CNAME, MX, TXT, or SRV records other than glue for its in-bailiwick nameservers

#### Scenario: Backend failure leaves stored state unchanged
- **WHEN** the backend rejects a domain create or nameserver replacement
- **THEN** the request fails and the stored domain and nameservers are unchanged

#### Scenario: No backend configured refused
- **WHEN** a caller creates or changes a domain while no DNS backend is configured
- **THEN** the response is 409

#### Scenario: Delete removes zone and frees the name
- **WHEN** the owner deletes a domain and the backend accepts the removal
- **THEN** the zone is removed from the backend and another user can create a domain with the same name

#### Scenario: Re-created domain publishes its own zone
- **WHEN** a deleted domain's name is created again with different nameservers
- **THEN** the backend zone carries the new nameservers

### Requirement: PTR synchronization with server IPs
For an assigned address in a reverse-enabled pool, the effective PTR name SHALL be the custom name when set, otherwise the server hostname, otherwise none. Assignment, release, deletion, hostname change, and move SHALL update the reverse zone through durable worker reconciliation that never fails the triggering server action.

#### Scenario: Assignment creates PTR from hostname
- **WHEN** an address in a reverse-enabled pool is assigned to a server with a hostname
- **THEN** the reverse zone receives a PTR record for the address pointing at the server hostname

#### Scenario: Assignment without hostname creates no PTR
- **WHEN** an address in a reverse-enabled pool is assigned to a server without a hostname
- **THEN** no PTR record exists for the address

#### Scenario: Hostname change updates automatic PTR
- **WHEN** the hostname of a server with an assigned address changes and the address has no custom PTR name
- **THEN** the reverse zone's PTR record for the address points at the new hostname

#### Scenario: Hostname change keeps custom override
- **WHEN** the hostname of a server changes and an assigned address has a custom PTR name
- **THEN** the PTR record for that address keeps the custom name

#### Scenario: Release removes PTR and override
- **WHEN** an assigned address is released
- **THEN** its PTR record is removed and its custom PTR name is cleared

#### Scenario: Server deletion removes PTRs
- **WHEN** a server with assigned addresses in a reverse-enabled pool is deleted
- **THEN** the PTR records for those addresses are removed

#### Scenario: Server move updates PTRs
- **WHEN** a server moves to another node and is reallocated to addresses in the destination pools
- **THEN** the old addresses lose their PTR records and the new addresses receive PTR records when their pools have reverse DNS enabled and the server has a hostname

#### Scenario: Backend outage does not fail assignment
- **WHEN** the DNS backend is unavailable while an address in a reverse-enabled pool is assigned to a server
- **THEN** the assignment succeeds and the PTR is reconciled when the backend recovers

#### Scenario: Reconciliation retries until success
- **WHEN** the worker's reconciliation push fails
- **THEN** the desired reverse zone is retried until a push succeeds

#### Scenario: Reconciliation is idempotent
- **WHEN** the worker pushes the same desired reverse zone twice
- **THEN** the backend holds one PTR record per address with the effective name

### Requirement: PTR overrides and permissions
The server owner or an administrator SHALL set or clear a custom PTR name for an address assigned to that server in a reverse-enabled pool. Invalid names SHALL fail with 422, disabled pools and unassigned addresses with 409, unknown addresses and strangers with 404, and visible callers without access with 403. Changes SHALL publish before answering and a backend failure SHALL leave the stored override unchanged.

#### Scenario: Owner sets custom PTR
- **WHEN** the owner sets a valid custom PTR name for an address assigned to their server in a reverse-enabled pool
- **THEN** the address's effective PTR name is the custom name and the backend holds the matching PTR record

#### Scenario: Owner clears custom PTR
- **WHEN** the owner clears the custom PTR name for an assigned address
- **THEN** the effective PTR name returns to the server hostname, or no PTR exists when the server has no hostname

#### Scenario: Invalid PTR name refused
- **WHEN** a caller sets a blank or invalid PTR name
- **THEN** the response is 422

#### Scenario: Reverse DNS disabled refused
- **WHEN** a caller sets a PTR name for an address in a pool whose reverse DNS is disabled
- **THEN** the response is 409

#### Scenario: Unassigned address refused
- **WHEN** a caller sets a PTR name for an address that is not assigned to a server
- **THEN** the response is 409

#### Scenario: Unknown address not found
- **WHEN** a caller sets a PTR name for an address that is not in the server's pool
- **THEN** the response is 404

#### Scenario: Stranger and unauthorized caller refused
- **WHEN** a stranger sets a PTR name for another user's server address, or a visible subuser without that access does
- **THEN** the stranger receives 404 and the subuser receives 403

#### Scenario: Administrator sets PTR on any server
- **WHEN** an administrator sets a custom PTR name for an address assigned to any server
- **THEN** the override is stored and published

#### Scenario: Backend failure leaves override unchanged
- **WHEN** the backend rejects a custom PTR set or clear
- **THEN** the request fails and the stored override is unchanged

### Requirement: Domain and reverse DNS interface
The interface SHALL offer a Domains page for callers holding `dns list`, a Nameservers section and per-IPv4-pool Reverse DNS switch on the admin Network screen, and an effective PTR name with owner and administrator set or clear controls on the server Network Allocations card. Controls SHALL be hidden without permission and the removed DNS surfaces SHALL stay absent.

#### Scenario: Domains page lists and creates
- **WHEN** a user holding `dns list` opens Domains and creates a domain from the sheet
- **THEN** the domain appears in the table with its nameservers and the sidebar offers Domains

#### Scenario: Domain nameserver sheet prefilled
- **WHEN** the user opens the create domain sheet
- **THEN** the name server rows are prefilled from the panel default nameservers

#### Scenario: Nameserver replacement and deletion
- **WHEN** the user edits a domain's nameservers in the sheet and later deletes the domain after confirmation
- **THEN** the table shows the replaced nameservers and then removes the domain

#### Scenario: Admin Network nameservers and reverse DNS toggle
- **WHEN** an administrator opens Network
- **THEN** the Nameservers section lists the panel nameserver hosts and each IPv4 IP group shows a Reverse DNS switch, and no DNS servers, plans, zones, records, domain forwarding, VPC, or security-group sections appear

#### Scenario: Disabling reverse DNS asks for confirmation
- **WHEN** an administrator turns off the Reverse DNS switch on an IPv4 IP group
- **THEN** a confirmation dialog explains that PTR records are removed before the change is sent

#### Scenario: Server Allocations shows and edits PTR
- **WHEN** the owner opens the server Network page for a server with an address in a reverse-enabled pool
- **THEN** the Allocations card shows the address's PTR name and source and offers an edit action to set or clear the custom name

#### Scenario: PTR control hidden without permission
- **WHEN** a caller without permission to change PTR opens the server Network page
- **THEN** the PTR name is read-only or absent and no PTR request is sent

#### Scenario: API refusal surfaced
- **WHEN** a domain, nameserver host, reverse DNS, or PTR request is refused by the API
- **THEN** the screen or sheet shows the API error and keeps its current state

#### Scenario: Removed DNS surfaces stay absent
- **WHEN** an administrator opens Network or a user opens Domains
- **THEN** no request is made to the removed DNS server, plan, zone, record, forwarding, or legacy PTR endpoints

### Requirement: DNS audit events
Domain creation and deletion, nameserver replacement, nameserver host changes, reverse DNS toggles, and PTR set or clear SHALL record audit entries naming the actor, the affected domain or pool, and the changed names or PTR name. PTR changes SHALL also appear in the server Activity Log, and audit entries SHALL NOT contain secrets.

#### Scenario: Domain and nameserver changes audited
- **WHEN** an owner creates a domain, replaces its nameservers, and deletes it
- **THEN** the audit log records each change with the actor, the domain, and the nameservers

#### Scenario: Reverse DNS toggle audited
- **WHEN** an administrator enables or disables reverse DNS for a pool
- **THEN** the audit log records the change with the actor and the pool

#### Scenario: PTR override audited and shown in activity
- **WHEN** the owner sets or clears a custom PTR name
- **THEN** the audit log records the actor, address, and PTR name, and the server Activity Log shows the change
