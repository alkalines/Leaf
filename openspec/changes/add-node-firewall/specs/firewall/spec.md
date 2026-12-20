# Spec Delta

## ADDED Requirements

### Requirement: Node firewall state
Every node SHALL have a UFW host firewall read live from the node agent. State SHALL report whether UFW is available with a reason when unavailable, whether it is enabled, and ordered rules carrying action (allow or deny), protocol (tcp, udp, icmp, or any), source, destination, and port, port range, or any. The panel SHALL NOT serve cached node firewall state as current, and an unreachable node SHALL report unreachable rather than an empty firewall.

#### Scenario: Read node firewall state
- **WHEN** an administrator reads a node's firewall
- **THEN** the response reports UFW availability, whether it is enabled, and the node's current rules read from the agent

#### Scenario: UFW unavailable
- **WHEN** the node agent cannot use UFW
- **THEN** the firewall state reports unavailable with the reason and changes return 503

#### Scenario: Unreachable node
- **WHEN** the node agent cannot be reached
- **THEN** the firewall request reports the node unreachable with 503 instead of returning an empty firewall

### Requirement: Node firewall application
Enabling, disabling, and replacing the rules of a node firewall SHALL apply through the node agent. Enabling SHALL keep forwarding allowed for hosted instances and SHALL refuse with 409 naming the agent gRPC port when no allow rule covers TCP to it; replacing rules on an enabled node SHALL apply the same refusal. Replacing rules SHALL preserve default policies and restore the previous rules and enabled state on failure. Disabling SHALL keep the rules.

#### Scenario: Replace node firewall rules
- **WHEN** an administrator replaces a node's rules with an allow TCP rule on port 22 and a deny rule on port 25
- **THEN** the node agent applies the complete rule list and the response reports those rules

#### Scenario: Enable node firewall
- **WHEN** an administrator enables a node's firewall while the rules allow TCP to the node's agent gRPC port
- **THEN** UFW is enabled with the current rules and forwarding remains allowed

#### Scenario: Enable refused without agent port rule
- **WHEN** an administrator enables a node's firewall while no allow rule covers the node's agent gRPC port
- **THEN** the response is 409 naming the port and the node's firewall is unchanged

#### Scenario: Replacing rules cannot cut off the panel
- **WHEN** an administrator replaces the rules of an enabled node so that no allow rule covers the node's agent gRPC port
- **THEN** the response is 409 naming the port and the node keeps its previous rules

#### Scenario: Disable keeps rules
- **WHEN** an administrator disables a node's firewall
- **THEN** UFW is disabled and the node's rules remain available for re-enabling

#### Scenario: Failed apply restores previous state
- **WHEN** the node agent fails while applying a new rule list
- **THEN** the agent restores the previous rules and enabled state and the API reports the failure

### Requirement: Node firewall HTTP endpoints
The panel SHALL expose `GET /api/v1/firewall/nodes` (list with live summaries), `GET /api/v1/nodes/{id}/firewall` (read), and `PUT` on `/api/v1/nodes/{id}/firewall` and `/api/v1/nodes/{id}/firewall/rules` (enable, disable, or replace rules). Listing SHALL require `firewall list`, reading `firewall view`, and changes `firewall update`; the list SHALL use the shared page, search, and filter contract and report unreachable nodes without failing.

#### Scenario: List node firewalls
- **WHEN** an administrator holding `firewall list` requests the node firewall list
- **THEN** each visible node appears with its firewall availability, enabled state, and rule count

#### Scenario: List reports unreachable node
- **WHEN** a node in the list cannot be reached
- **THEN** that node appears as unreachable without failing the list

### Requirement: Node firewall HTTP errors
A caller without the required permission SHALL receive 403; an unknown or node-restricted node SHALL receive 404; a malformed id SHALL receive 400; invalid rules SHALL receive 422 without contacting the node; an unavailable or unreachable node SHALL receive 503 on changes.

#### Scenario: Permission boundaries
- **WHEN** a caller lacks `firewall view` or `firewall update` and attempts to read or change a node firewall
- **THEN** the response is 403

#### Scenario: Node restriction
- **WHEN** a node-restricted administrator requests a node outside their restriction
- **THEN** the response is 404

#### Scenario: Invalid rule rejected
- **WHEN** a caller sends a rule with an unknown protocol or an inverted port range
- **THEN** the response is 422 and the node is not contacted

### Requirement: Node firewall audit
Enabling, disabling, and replacing the rules of a node firewall SHALL append an audit entry with the actor, the node as subject, the event, the outcome, the previous and new enabled state, and the previous and new rule count, and SHALL record failed attempts with a failure outcome. Audit entries SHALL NOT contain secrets and SHALL be written after the node reports the outcome.

#### Scenario: Enable audited
- **WHEN** an administrator enables a node's firewall
- **THEN** an audit entry records the actor, the node, the enabled change, and the outcome

#### Scenario: Rules change audited
- **WHEN** an administrator replaces a node's firewall rules
- **THEN** an audit entry records the actor, the node, and the previous and new rule counts

#### Scenario: Failed change audited
- **WHEN** the node refuses or fails a firewall change
- **THEN** an audit entry records the failure outcome and the node remains unchanged

### Requirement: Node firewall editor modes
The node firewall editor SHALL offer Simple and Advanced modes through an icon button group without tabs, with an enable or disable control beside it. Simple mode SHALL list allowed ports and add a port through an Add rule sheet with a port field and presets for SSH, Standard HTTP, Standard HTTPS, RDP, MySQL, and PostgreSQL. Advanced mode SHALL show Action, Source, Destination, Ports, and Protocol read-only with Edit switching to inline editors and staging Add rule and Remove until Save.

#### Scenario: Simple mode adds a port from a preset
- **WHEN** an administrator opens Add rule in Simple mode, picks the Standard HTTP preset, and submits
- **THEN** the sheet closes, the editor sends an allow TCP rule on port 80, and the port is listed

#### Scenario: Simple mode keeps the API refusal
- **WHEN** saving a port from the Add rule sheet fails
- **THEN** the sheet stays open and shows the API error

#### Scenario: Advanced mode edits inline
- **WHEN** an administrator chooses Edit, changes a rule's Action, Source, and Protocol, and chooses Save
- **THEN** the editor sends the updated rule list without opening a sheet and returns the table to read-only

#### Scenario: Advanced mode stages until Save
- **WHEN** an administrator chooses Edit, adds or removes rules, and chooses Save
- **THEN** no rule request is sent before Save and the table reflects the saved list after Save

### Requirement: Node firewall editor states
Saves SHALL apply the complete rule list and keep API refusals visible. Disabling SHALL ask for an Are you sure? confirmation. An unavailable firewall SHALL show its reason without rule or enable controls, and an unreachable node SHALL show its error without cached rules.

#### Scenario: Disable asks for confirmation
- **WHEN** an administrator chooses Disable firewall and confirms the Are you sure? dialog
- **THEN** the editor disables the node firewall and keeps the rules

#### Scenario: Unavailable firewall has no controls
- **WHEN** a node reports UFW unavailable
- **THEN** the editor shows the reason and no rule or enable controls

### Requirement: Firewall plan retirement
Firewall plans SHALL NOT be managed. The panel SHALL NOT expose the firewall plan endpoints, the firewall plan entity, or the plan assignment on a server firewall; server firewall rules SHALL be managed directly per server and node firewalls per node. Existing plan assignments SHALL be dropped and the existing server firewall rules SHALL remain.

#### Scenario: Plan endpoints removed
- **WHEN** a caller requests any `/api/v1/firewall/plans` route
- **THEN** the response is 404

#### Scenario: Server firewall has no plan
- **WHEN** a server's firewall is read
- **THEN** it reports only its rules and no plan assignment

### Requirement: Server firewall rules
An administrator SHALL view and manage per-server firewall rules and SHALL push the complete rule list to the server's node provider. Replacing rules SHALL persist them only after the node accepts them, and clearing the server firewall SHALL remove the rules from the node. Server firewall reads SHALL remain available to callers with server access, and changes SHALL require the firewall update permission.

#### Scenario: View server rules
- **WHEN** an administrator opens the server firewall
- **THEN** the server's current rules appear

#### Scenario: Replace server rules
- **WHEN** an administrator replaces a server's rules with a deny rule on port 22
- **THEN** the node receives the rules and the server reports them

#### Scenario: Node refusal keeps previous rules
- **WHEN** the node rejects a rule update
- **THEN** the request reports the failure and the server keeps its previous rules

#### Scenario: Clear server firewall
- **WHEN** an administrator clears a server's firewall
- **THEN** the node removes the rules and the server reports no rules

## REMOVED Requirements

### Requirement: Firewall plans
**Reason**: Firewall plans are retired; server firewall rules are managed directly and node firewalls are managed per node through UFW.
**Migration**: Use `/api/v1/servers/{id}/firewall/rules` for server rules and the node firewall endpoints for node rules; plan data is dropped.

### Requirement: Apply firewall to server
**Reason**: Applying plans is retired with firewall plans.
**Migration**: Replace server rules directly through `/api/v1/servers/{id}/firewall/rules`.

### Requirement: Server firewall
**Reason**: Replaced by Server firewall rules; the requirement's node firewall enable/disable and bulk plan application are retired with firewall plans and the live node firewall.
**Migration**: Use Server firewall rules for direct per-server rules and the node firewall requirements for node UFW management.

### Requirement: CSF and native firewall
**Reason**: Replaced by the UFW node firewall managed through the node agent.
**Migration**: Use the node firewall endpoints; nodes without UFW report the firewall unavailable.
