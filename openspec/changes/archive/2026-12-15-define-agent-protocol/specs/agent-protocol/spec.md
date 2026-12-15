# Spec Delta

## Purpose

The gRPC contract between the panel and the node agent: what each side can rely on when it opens the `agent.v1.NodeAgent` service.

## ADDED Requirements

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
