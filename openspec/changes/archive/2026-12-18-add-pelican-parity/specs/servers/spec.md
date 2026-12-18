# Spec Delta

## ADDED Requirements

### Requirement: Server limits and feature quotas
A server SHALL carry resource limits of memory, swap (with -1 meaning unlimited), disk, IO weight, CPU percentage, CPU pinning threads, and the OOM killer flag, plus feature limits for databases, allocations, and backups. A limit outside its allowed range SHALL be rejected. A new server SHALL default its database, allocation, and backup limits to zero.

#### Scenario: Limits stored
- **WHEN** an administrator sets swap to -1 and CPU to 200
- **THEN** the server reports swap unlimited and CPU 200

#### Scenario: Invalid IO weight rejected
- **WHEN** an administrator sets IO weight to 2000
- **THEN** the response is 422

#### Scenario: Feature limits default
- **WHEN** a server is created without feature limits
- **THEN** its database, allocation, and backup limits are zero

### Requirement: Server settings
A user with the matching permission SHALL rename the server, change its description (when editable descriptions are enabled), change its Docker image to one of its egg's images, upload or remove the server icon, and set whether the egg install script is skipped. Changing the image to a value outside the egg SHALL be rejected. Each change SHALL record an activity event.

#### Scenario: Rename
- **WHEN** the owner renames the server
- **THEN** the server carries the new name

#### Scenario: Description disabled
- **WHEN** editable descriptions are disabled and the owner tries to change the description
- **THEN** the response is 403

#### Scenario: Image changed
- **WHEN** the owner selects another image from the egg's images
- **THEN** the server reports the new image

#### Scenario: Icon uploaded
- **WHEN** the owner with icon permission uploads an image
- **THEN** the server reports the new icon and removal restores the default

#### Scenario: Skip install script
- **WHEN** an administrator marks the server to skip install scripts
- **THEN** a reinstall leaves the install script unrun

### Requirement: Resource utilization snapshot
The panel SHALL expose the server's current resource utilization (CPU, memory, disk, network) to the owner or an administrator, and SHALL report the node as unreachable instead of returning empty readings.

#### Scenario: Utilization read
- **WHEN** the owner requests current resources
- **THEN** the latest CPU, memory, disk, and network readings appear

#### Scenario: Unreachable node on resources
- **WHEN** the server's node cannot be reached
- **THEN** the request reports the node as unreachable

### Requirement: Server allocations by the owner
A user with allocation permission SHALL list the server's allocations, add a free allocation within the allocation limit, change notes, mark an allocation primary, and release an allocation. Releasing the last allocation SHALL be refused, releasing the primary SHALL promote the lowest-id remaining allocation, and releasing SHALL clear notes, lock, and port display flags.

#### Scenario: Add allocation
- **WHEN** the owner adds an allocation and the server is below its limit
- **THEN** a free allocation on the server's node is bound to it

#### Scenario: Allocation limit reached
- **WHEN** the server already holds allocations equal to its limit
- **THEN** the response is 409

#### Scenario: Last allocation kept
- **WHEN** the owner tries to release the server's only allocation
- **THEN** the request is refused

#### Scenario: Primary released
- **WHEN** the owner releases the primary allocation and another remains
- **THEN** the remaining allocation with the lowest id becomes primary

#### Scenario: Release resets attributes
- **WHEN** an allocation with notes and a lock is released
- **THEN** the allocation is free with empty notes and unlocked

#### Scenario: Locked allocation protected
- **WHEN** a user without node update permission tries to release a locked allocation
- **THEN** the response is 403

#### Scenario: Client allocation disabled
- **WHEN** client allocation creation is disabled
- **THEN** adding an allocation returns 403

#### Scenario: New allocation within range
- **WHEN** client allocation creation is enabled and no free allocation exists in the configured range
- **THEN** a new allocation is created within the range and bound to the server

### Requirement: Reinstall
A user with reinstall permission or an administrator SHALL reinstall a server, entering the installing state and asking the node to rerun the egg's install script. The node's success report SHALL return the server to its prior state; a failure SHALL set the reinstall-failed state with the reason. A suspended server SHALL remain suspended after reinstall.

#### Scenario: Reinstall accepted
- **WHEN** the owner reinstalls a running server
- **THEN** the response is 202 and the server enters the installing state

#### Scenario: Reinstall succeeds
- **WHEN** the node reports the reinstall succeeded
- **THEN** the server returns to running

#### Scenario: Reinstall fails
- **WHEN** the node reports the reinstall failed
- **THEN** the server is marked reinstall failed with the reason

### Requirement: Toggle install state and install logs
An administrator SHALL mark a server installed or uninstalled and SHALL view the server's install logs. Marking a server installed records its install time; marking it uninstalled clears the install time and blocks user operations until reinstalled.

#### Scenario: Mark uninstalled
- **WHEN** an administrator marks an installed server uninstalled
- **THEN** the server has no install time and user operations return 409

#### Scenario: Mark installed
- **WHEN** an administrator marks an uninstalled server installed
- **THEN** the install time is recorded and user operations resume

#### Scenario: Install logs shown
- **WHEN** an administrator requests the install logs
- **THEN** the node's install output is returned

### Requirement: Server deletion variants
An administrator SHALL delete a server normally or with force. A normal deletion SHALL fail if the node cannot be reached; a forced deletion SHALL remove the panel record despite node errors and report the node error. Deletion SHALL release the server's allocations and SHALL optionally keep successful backups. Deleting a server the node reports as unknown SHALL still remove the panel record. Deletion SHALL also remove the server's databases from their hosts.

#### Scenario: Normal deletion
- **WHEN** an administrator deletes a server and the node confirms
- **THEN** the server record is removed and its allocations are free

#### Scenario: Node unreachable blocks normal deletion
- **WHEN** an administrator deletes a server normally and the node is unreachable
- **THEN** the deletion fails and the record remains

#### Scenario: Forced deletion
- **WHEN** an administrator force-deletes a server whose node is unreachable
- **THEN** the record is removed and the response reports the node error

#### Scenario: Keep backups
- **WHEN** an administrator deletes a server keeping backups
- **THEN** its successful backups remain without a server

### Requirement: Server external identifier lookup
An administrator SHALL look up a server by its external identifier and receive that server or 404 when none matches.

#### Scenario: Server found by external id
- **WHEN** an administrator requests the server with external identifier `ext-srv`
- **THEN** the matching server is returned

#### Scenario: Unknown server external id
- **WHEN** no server carries the requested external identifier
- **THEN** the response is 404

### Requirement: Conflict states block user actions
A server SHALL be in a conflict state while suspended, installing, uninstalled, restoring a backup, transferring, or on a node in maintenance. User-initiated operations that change the server SHALL be refused with 409 while it is in a conflict state.

#### Scenario: Action during install
- **WHEN** the owner tries to change startup during installation
- **THEN** the response is 409

#### Scenario: Action during maintenance
- **WHEN** the owner tries to start a server whose node is in maintenance
- **THEN** the response is 409

### Requirement: Server detail interface covers the new operations
The server detail interface SHALL offer tabs for console, files, backups, schedules, databases, mounts, allocations, subusers, startup, webhooks, activity, and settings, exposing the operations the API allows. Controls the caller lacks permission for SHALL be hidden and server-side refusals SHALL be shown as errors.

#### Scenario: Owner sees file browser
- **WHEN** the owner opens the files tab
- **THEN** the current directory lists with actions for the owner's permissions

#### Scenario: Subuser sees limited controls
- **WHEN** a subuser without backup permission opens the server
- **THEN** the backups tab is absent

### Requirement: Caller access on a server
The panel SHALL report the caller's effective permissions on a server, and whether the caller holds every permission as the owner or an administrator, so interfaces can hide controls the caller lacks permission for. A caller who cannot see the server SHALL receive 404.

#### Scenario: Subuser sees only the granted permissions
- **WHEN** a subuser granted file read asks for their access on the server
- **THEN** the response lists file read and websocket connect, omits backup read, and does not report full access

#### Scenario: Owner and administrator hold everything
- **WHEN** the owner or an administrator with server update asks for their access
- **THEN** the response reports full access and every server permission

#### Scenario: Stranger gets not found
- **WHEN** an account with no access to the server asks for its access
- **THEN** the response is 404

## MODIFIED Requirements

### Requirement: Server record
Every server SHALL have a unique id, a short identifier, an owner, a hosting node, a name, a kind (VM, container, or game), a resource spec of CPU cores, memory and disk, an image, and provider-specific extras; a non-positive resource value is rejected. A server also carries optional hostname, template or ISO, notes, tags, lock and rescue flags, bandwidth, speed caps, plan, suspension flags, and VM configuration. A game server also carries its egg, startup, variables, and presentation fields.

#### Scenario: Valid record accepted
- **WHEN** a server is created with a positive resource spec
- **THEN** the record carries owner, node, name, kind, resources, image, and extras

#### Scenario: Non-positive resource rejected
- **WHEN** a server is created with zero or negative CPU cores, memory, or disk
- **THEN** creating the record fails with a validation error

#### Scenario: Organization-owned server
- **WHEN** a server is created with an organization as its owner
- **THEN** the record carries that organization as its owner

#### Scenario: Lifecycle fields stored
- **WHEN** a server is created with a hostname and template
- **THEN** the record carries both and defaults its lock and rescue flags to off

#### Scenario: Game server carries startup
- **WHEN** a game server is created with an egg
- **THEN** the record carries the egg, its startup command, variable values, description, icon, external identifier, Docker labels, skip-install-scripts flag, and install time

#### Scenario: Short identifier assigned
- **WHEN** a server is created
- **THEN** it carries an eight-character short identifier unique across servers

### Requirement: Only the owner or an admin may act on a server
Reading, changing, powering, or deleting a server SHALL be allowed only to its owner (the owning user or a member of the owning organization according to their role), an administrator, or a subuser holding the permission for that action. Any other user is refused.

#### Scenario: Owner reads their server
- **WHEN** the owner asks for their server
- **THEN** the server is returned

#### Scenario: Stranger refused
- **WHEN** a user who is neither the owner nor an administrator asks for the server
- **THEN** the request is refused as if the server did not exist

#### Scenario: Organization member allowed
- **WHEN** a member of the owning organization asks for the server
- **THEN** the server is returned

#### Scenario: Subuser acts within permission
- **WHEN** a subuser with power permission restarts the server
- **THEN** the action is accepted

### Requirement: Server state machine
A server SHALL be in exactly one state: `provisioning`, `running`, `stopped`, `error`, `deleting`, `rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`, `installing`, `install_failed`, `reinstall_failed`, `suspended`, or `restoring_backup`. Only the transitions defined by the lifecycle SHALL be accepted; any other transition SHALL fail with a conflict error.

#### Scenario: Install transitions
- **WHEN** a provisioning, running, or stopped server starts an install
- **THEN** its state becomes `installing`, and from there it may become `running`, `install_failed`, or `reinstall_failed`

#### Scenario: Suspension transitions
- **WHEN** a running or stopped server is suspended and later unsuspended
- **THEN** its state goes `suspended` and back to `stopped`

#### Scenario: Restore transitions
- **WHEN** a running or stopped server starts restoring a backup
- **THEN** its state becomes `restoring_backup` and returns to `running` on success

#### Scenario: Provisioning completes
- **WHEN** a provisioning server is marked as running
- **THEN** its state becomes `running`

#### Scenario: Stop and restart
- **WHEN** a running server is stopped and then started again
- **THEN** its state goes `running → stopped → running`

#### Scenario: Invalid transition rejected
- **WHEN** a provisioning server is marked as stopped
- **THEN** the transition is rejected with a conflict error and the state stays `provisioning`

#### Scenario: Failure from any state
- **WHEN** a server in any state is marked as errored with a reason
- **THEN** its state becomes `error` and the record carries the failure reason

#### Scenario: Suspension round trip
- **WHEN** a running server is suspended and later unsuspended
- **THEN** its state goes `running → suspended → stopped` and unsuspension returns it to `stopped`

#### Scenario: Install failure recorded
- **WHEN** a server in `installing` reports failure
- **THEN** its state becomes `install_failed` with the reason

#### Scenario: Restore returns to running
- **WHEN** a server in `restoring_backup` finishes restoring
- **THEN** its state becomes `running`

#### Scenario: Reinstall preserves suspension
- **WHEN** a suspended server finishes reinstalling
- **THEN** its state remains `suspended`

### Requirement: Suspension
An administrator SHALL suspend a server, stopping the instance, marking it suspended, and pushing the state to its node; an administrator or the owner SHALL unsuspend it, clearing suspension, pushing the state, and leaving it stopped until started. Suspending a suspended server or unsuspending a normal one is a no-op. Suspension is refused with 409 during an active transfer. A suspended server refuses user power and lifecycle actions with 409, and suspension is logged.

#### Scenario: Suspend running server
- **WHEN** an administrator suspends a running server
- **THEN** the instance stops and the server reports suspended

#### Scenario: Suspended server refuses power
- **WHEN** the owner tries to start a suspended server
- **THEN** the response is 409

#### Scenario: Unsuspend clears suspension
- **WHEN** an administrator unsuspends a suspended server
- **THEN** the server reports not suspended and can be started

#### Scenario: Suspend pushes state to node
- **WHEN** an administrator suspends a server whose node is reachable
- **THEN** the node receives the suspended configuration and stops the instance

#### Scenario: Suspend during transfer refused
- **WHEN** an administrator suspends a server with an active transfer
- **THEN** the response is 409

#### Scenario: Suspension no-op
- **WHEN** an administrator suspends an already suspended server
- **THEN** the server stays suspended and no state change is recorded
