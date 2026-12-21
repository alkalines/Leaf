# Spec Delta

## MODIFIED Requirements

### Requirement: A server needs a live node
Creating a server SHALL require choosing a node that is online, with room for the requested resources and a free port allocation. A request naming an offline or unknown node SHALL be rejected. A request the node cannot fit SHALL be rejected with a conflict whose detail names the node and each resource that does not fit, with the requested and available amounts. A node without a free port allocation SHALL be rejected with a conflict whose detail names the node.

#### Scenario: Online node accepted
- **WHEN** a server is created on an online node
- **THEN** the request is accepted and provisioning starts

#### Scenario: Offline node rejected
- **WHEN** a server is created naming an offline node
- **THEN** the request is rejected with a conflict naming the node and its state

#### Scenario: Capacity refusal names the resource
- **WHEN** a server is created whose memory request exceeds the node's free memory
- **THEN** the request is rejected with a conflict whose detail names the node and the memory requested and available

#### Scenario: Allocation refusal names the node
- **WHEN** a server is created on a node with no free port allocation
- **THEN** the request is rejected with a conflict whose detail names the node

### Requirement: Server list and creation
The interface SHALL list the user's servers with their state in a virtual machines list and a containers list, and offer a creation dialog that names the node and resources for the list's kind. A created server appears in the list in the provisioning state and updates to running as provisioning completes. A server whose creation or provisioning failed SHALL show its recorded failure reason in the list under its status badge.

#### Scenario: Create through the interface
- **WHEN** the user fills the creation dialog and submits it
- **THEN** the server appears in the list and becomes running without a manual refresh

#### Scenario: Only own servers listed
- **WHEN** a regular user opens a server list
- **THEN** only their servers appear

#### Scenario: Creation refusal shows the reason
- **WHEN** the creation request is refused by the API
- **THEN** the dialog shows the API's detail message

#### Scenario: Failed provisioning shows the reason
- **WHEN** a server in the list carries a failure reason
- **THEN** the list shows that reason under the server's status badge
