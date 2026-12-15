# Agent Protocol Specification

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## Requirements

### Requirement: Node identity over the wire
A call that asks the agent for node information SHALL return the node's identity: its kinds of instance, and the versions of the software it runs. The panel can rely on this to know what a node can host before it schedules anything.

#### Scenario: Panel asks who the node is
- **WHEN** the panel calls node information on a connected agent
- **THEN** the agent answers with the node's id, its instance kinds, and its software versions

### Requirement: Streams for stats
A call that opens a node stats stream SHALL return node-level resource readings repeatedly until the caller cancels; likewise a per-instance stats stream for instance-level readings. The panel can rely on receiving fresh readings while the stream is open.

#### Scenario: Stats keep arriving
- **WHEN** the panel holds an instance stats stream open
- **THEN** it receives more than one reading while the stream is open

### Requirement: Creation reports progress
A call to create an instance SHALL return a progress stream: step-by-step provisioning progress, ending in success with the provider id, or failure with an error. The panel can rely on the final message to tell those apart.

#### Scenario: Successful creation
- **WHEN** the panel requests creation of an instance and the provider succeeds
- **THEN** the progress stream ends with success and the provider id of the created instance

#### Scenario: Failed creation
- **WHEN** the panel requests creation of an instance and the provider fails
- **THEN** the progress stream ends with failure and the error text

### Requirement: Lifecycle and console calls
The service SHALL expose: instance delete, power action, and instance status as request-response calls, and a bidirectional console stream where input flows to the instance and output flows back. Instance specs carry kind, cpu, memory, disk, image, and provider extras.

#### Scenario: Console is bidirectional
- **WHEN** the panel sends console input on an open console stream
- **THEN** output produced by the instance in response arrives on the same stream

### Requirement: Health checking
The service SHALL expose standard gRPC health checking so the panel can tell a reachable, ready agent from an unreachable one.

#### Scenario: Healthy agent answers health checks
- **WHEN** the panel sends a gRPC health check to a running agent
- **THEN** the agent answers serving

### Requirement: The agent serves the protocol over mTLS
The agent SHALL serve the `NodeAgent` service, health checking, and reflection, and SHALL accept connections only from clients presenting a certificate from the panel's certificate authority. A client without a valid certificate SHALL be rejected.

#### Scenario: mTLS client accepted
- **WHEN** a client with a certificate from the panel's authority connects and calls node information
- **THEN** the agent answers with the node's identity

#### Scenario: Unauthenticated client rejected
- **WHEN** a client without a valid certificate connects
- **THEN** the connection is rejected before any service call is answered

### Requirement: Dispatch by instance kind
The agent SHALL route each instance operation to the provider registered for that instance's kind. An operation for a kind no registered provider serves SHALL fail with an error naming the kind.

#### Scenario: Mock provider answers
- **WHEN** a creation is requested for a kind the mock provider serves
- **THEN** the request goes to the mock provider and its progress is streamed back

#### Scenario: Unsupported kind rejected
- **WHEN** an operation is requested for a kind no provider serves
- **THEN** the agent answers with an error naming the unsupported kind

### Requirement: Mock provider behavior
The mock provider SHALL simulate provisioning with streamed progress and succeed; on success it reports status running, emits stats periodically on a stats stream, and echoes console input back as console output.

#### Scenario: Mock provisioning succeeds
- **WHEN** the mock provider creates an instance
- **THEN** progress messages are followed by success and an assigned provider id

#### Scenario: Mock console echoes
- **WHEN** console input is sent to a mock instance
- **THEN** the same text comes back as console output

### Requirement: The pool reconnects to agents
The panel's connection to a node SHALL be established on first use and re-established after a failure, without restarting the panel. A gateway call made after the agent went away and came back SHALL succeed again.

#### Scenario: First call connects
- **WHEN** the panel makes its first gateway call to a node
- **THEN** a connection is established lazily and the call succeeds

#### Scenario: Call after agent restart
- **WHEN** the node agent restarts and the panel makes a gateway call
- **THEN** the pool re-establishes the connection and the call succeeds

### Requirement: Incus hosts containers
For container instances, the agent SHALL create, delete, power, and report the status of instances in Incus, streaming provisioning progress and reporting the provider id of a created instance. A failing Incus operation SHALL surface as creation failure with the reason.

#### Scenario: Container created in Incus
- **WHEN** the panel requests creation of a container on the Incus provider
- **THEN** an Incus instance exists, progress was streamed, and the provider id refers to it

#### Scenario: Container stopped and started
- **WHEN** stop and start power actions run for a container
- **THEN** the Incus instance's state follows the actions

#### Scenario: Incus failure reported
- **WHEN** the Incus operation for a creation fails
- **THEN** the progress stream ends with failure and the Incus error text

### Requirement: Wings hosts game servers
For game instances, the agent SHALL manage servers through the Wings fork, and the fork SHALL get its configuration by calling the shim instead of a real panel, so a game server created through the panel is created in Wings and its lifecycle is managed there.

#### Scenario: Game server created through Wings
- **WHEN** the panel requests creation of a game server on the Wings provider
- **THEN** a server exists in Wings and its state is reported back to the panel

#### Scenario: Wings gets its configuration from the shim
- **WHEN** the Wings fork boots and fetches the servers it manages
- **THEN** it calls the shim and receives the configuration the agent was given over gRPC
