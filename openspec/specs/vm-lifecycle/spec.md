# VM Lifecycle Specification

## Purpose

Operations that change the operating system, identity, and runtime configuration of an existing server without deleting its record.

## Requirements

### Requirement: OS rebuild
A user with server rebuild permission or an administrator SHALL rebuild a server from an OS template, resetting the root password and optionally the hostname. Rebuild SHALL be refused while the server is provisioning, deleting, migrating, rescuing, or locked. The server SHALL enter the rebuilding state, the node SHALL reinstall, and the panel SHALL return it to running or error with the reason. Rebuild SHALL obey the reinstall limit and record one reinstall entry.

#### Scenario: Rebuild completes
- **WHEN** the owner rebuilds a running server from an OS template
- **THEN** the server enters the rebuilding state, the node reinstalls the OS, and the server returns to running

#### Scenario: Rebuild limit reached
- **WHEN** the server has already reached its reinstall limit
- **THEN** the request is rejected with 409

#### Scenario: Rebuild failure
- **WHEN** the node fails to rebuild the server
- **THEN** the server enters error with the node's reason recorded

#### Scenario: Rebuild while busy refused
- **WHEN** the owner requests a rebuild while the server is migrating
- **THEN** the response is 409

#### Scenario: Rebuild on locked server refused
- **WHEN** the owner requests a rebuild on a locked server
- **THEN** the response is 409

#### Scenario: Rebuild in rescue refused
- **WHEN** the owner requests a rebuild while rescue mode is enabled
- **THEN** the response is 409

#### Scenario: Rebuild requires root password
- **WHEN** the owner requests a rebuild without a root password
- **THEN** the response is 422

#### Scenario: Rebuild hostname validated
- **WHEN** the owner supplies a hostname that is not a valid hostname
- **THEN** the response is 422

#### Scenario: Rebuild password strength enforced
- **WHEN** the owner supplies a root password below the configured strength or missing the Windows complexity rule
- **THEN** the response is 422

#### Scenario: Rebuild records reinstall entry
- **WHEN** a rebuild is accepted
- **THEN** a reinstall entry is recorded for the server and OS

### Requirement: Server clone
An administrator SHALL clone a server, stopped or running, into a new server on the same node or a chosen node; non-administrators SHALL be refused. The clone SHALL copy the source configuration, image, resources, and optionally its disks. A live clone SHALL use an internal snapshot and SHALL fail if the snapshot cannot be created. The new server SHALL appear in provisioning and follow the normal provisioning flow. Cloning a locked server SHALL be refused.

#### Scenario: Clone stopped server
- **WHEN** an administrator clones a stopped server with disks included
- **THEN** a new server is created with the same configuration and becomes running

#### Scenario: Non-administrator clone refused
- **WHEN** a non-administrator requests a clone of their server
- **THEN** the response is 403

#### Scenario: Live clone snapshot failure
- **WHEN** a live clone cannot create the snapshot
- **THEN** the clone fails with the snapshot reason and no new server remains

#### Scenario: Clone name collision
- **WHEN** the clone name matches an existing server on the node
- **THEN** the request is rejected with 409

#### Scenario: Clone of locked server refused
- **WHEN** an administrator clones a locked server
- **THEN** the response is 409

### Requirement: Rescue mode
An administrator or a user with rescue permission SHALL enable rescue mode on a server, setting a rescue password and booting a rescue image. Enabling SHALL record the rescue flag and boot the server into rescue; disabling SHALL remove the flag and restore normal boot. A server in rescue mode SHALL reject normal rebuild, clone, and power operations, and a locked server SHALL refuse rescue.

#### Scenario: Enable rescue
- **WHEN** the owner enables rescue mode with a password
- **THEN** the server boots the rescue image and reports rescue mode enabled

#### Scenario: Disable rescue
- **WHEN** the owner disables rescue mode
- **THEN** the server boots normally and the rescue flag is cleared

#### Scenario: Rescue blocks rebuild
- **WHEN** the owner requests a rebuild while rescue mode is enabled
- **THEN** the response is 409

#### Scenario: Rescue requires password
- **WHEN** the owner enables rescue mode without a password
- **THEN** the response is 422

#### Scenario: Disable rescue when inactive refused
- **WHEN** the owner disables rescue mode while it is not enabled
- **THEN** the response is 409

#### Scenario: Rescue on locked server refused
- **WHEN** the owner enables rescue mode on a locked server
- **THEN** the response is 409

### Requirement: Server lock and self-shutdown
An administrator SHALL lock a server to prevent power and lifecycle actions until unlocked; a locked server SHALL still be readable. A user SHALL enable self-shutdown so the server powers off at a configured time. A locked server SHALL reject power actions and self-shutdown changes with 409.

#### Scenario: Lock blocks power
- **WHEN** an administrator locks a running server and the owner tries to stop it
- **THEN** the response is 409

#### Scenario: Lock blocks rebuild
- **WHEN** an administrator locks a server and the owner tries to rebuild it
- **THEN** the response is 409

#### Scenario: Self-shutdown configured
- **WHEN** the owner configures self-shutdown for a server
- **THEN** the server powers off at the configured time and records the action

### Requirement: Hostname and root password
A user with the matching permission SHALL change a server's hostname and root password. Changing the root password SHALL be accepted only when the server is running; changing the hostname SHALL update the server record and the node configuration. A hostname containing characters outside letters, digits, underscore, hyphen, and dot SHALL be rejected with 422. A locked server SHALL refuse both changes with 409.

#### Scenario: Root password changed
- **WHEN** the owner sets a new root password on a running server
- **THEN** the node receives the change and the server reports success

#### Scenario: Root password on stopped server refused
- **WHEN** the owner sets a new root password on a stopped server
- **THEN** the response is 409

#### Scenario: Hostname changed
- **WHEN** the owner changes the server hostname
- **THEN** the record carries the new hostname and the node configuration is updated

#### Scenario: Invalid hostname rejected
- **WHEN** the owner submits a hostname containing invalid characters
- **THEN** the response is 422

#### Scenario: Empty hostname rejected
- **WHEN** the owner submits an empty hostname
- **THEN** the response is 422

#### Scenario: Hostname change on locked server refused
- **WHEN** the owner changes the hostname of a locked server
- **THEN** the response is 409

### Requirement: Advanced VM configuration
An administrator SHALL configure boot order, CD-ROMs, CPU topology, pinning, CPU mode, NUMA, disk cache, IO mode, IOPS and bandwidth limits, memory overcommit, and MAC anti-spoofing. Invalid values SHALL be rejected with 422. Running-server changes SHALL apply or be refused per node capability. Boot order SHALL use disk and cdrom entries. CPU mode and VNC keymap SHALL be node-supported values.

#### Scenario: Boot order saved
- **WHEN** an administrator sets the boot order to disk then CD-ROM
- **THEN** the server reports the new boot order

#### Scenario: Invalid boot order rejected
- **WHEN** an administrator submits a boot order outside the disk and cdrom format
- **THEN** the response is 422

#### Scenario: Invalid CPU topology rejected
- **WHEN** an administrator sets sockets, cores, and threads that do not match the CPU count
- **THEN** the response is 422

#### Scenario: Zero CPU topology value rejected
- **WHEN** an administrator sets any CPU topology value to zero
- **THEN** the response is 422

#### Scenario: Live disk limit applied
- **WHEN** an administrator sets a disk IOPS limit on a running server
- **THEN** the node applies the limit and the server reports it

#### Scenario: Invalid CPU threshold rejected
- **WHEN** an administrator sets a CPU threshold outside 1 to 100
- **THEN** the response is 422

#### Scenario: CPU threshold window rejected
- **WHEN** an administrator sets a CPU threshold window of zero or not a multiple of five minutes
- **THEN** the response is 422

#### Scenario: CPU threshold without action rejected
- **WHEN** an administrator enables the CPU threshold with neither alert nor suspend selected
- **THEN** the response is 422

#### Scenario: Invalid VNC keymap rejected
- **WHEN** an administrator sets a VNC keymap not in the node's list
- **THEN** the response is 422

### Requirement: OS reinstall limits
A server SHALL carry an OS reinstall limit, set from its VPS plan and overridable by an administrator, with a default of zero meaning unlimited. Each rebuild SHALL count as one reinstall. An administrator SHALL reset the counter and SHALL be able to rebuild past the limit; a user SHALL NOT.

#### Scenario: Limit default unlimited
- **WHEN** a server is created without a reinstall limit
- **THEN** rebuilds are unlimited

#### Scenario: Limit from plan overridden
- **WHEN** an administrator sets a server's limit below its plan's
- **THEN** the server's limit applies

#### Scenario: User blocked past limit
- **WHEN** a user rebuilds past the limit
- **THEN** the response is 409

#### Scenario: Admin resets counter
- **WHEN** an administrator resets the reinstall counter
- **THEN** the count reads zero

#### Scenario: Admin rebuilds past limit
- **WHEN** an administrator rebuilds past the limit
- **THEN** the rebuild proceeds

### Requirement: CPU mode, pinning, NUMA, disk cache, and memory overcommit
An administrator SHALL set the CPU mode to a node-supported value (host-passthrough, host-model, or custom model), CPU pinning as a list of host core indices with each index within the node's core count, NUMA on or off with optional node placement, the disk cache mode to a node-supported value (none, writethrough, writeback, directsync, or unsafe), the IO mode (threads or native), and a memory overcommit ratio of at least 1. Values outside the allowed sets SHALL be rejected with 422.

#### Scenario: CPU mode set
- **WHEN** an administrator sets CPU mode to host-passthrough
- **THEN** the server reports it and the node applies it

#### Scenario: Invalid CPU mode rejected
- **WHEN** an administrator sets CPU mode to an unsupported value
- **THEN** the response is 422

#### Scenario: Pinning index out of range rejected
- **WHEN** an administrator pins a server to a host core beyond the node's core count
- **THEN** the response is 422

#### Scenario: NUMA enabled
- **WHEN** an administrator enables NUMA with placement
- **THEN** the server reports NUMA enabled with its placement

#### Scenario: Disk cache mode set
- **WHEN** an administrator sets the disk cache to writethrough
- **THEN** the server reports the mode

#### Scenario: Overcommit below one rejected
- **WHEN** an administrator sets an overcommit ratio below 1
- **THEN** the response is 422

### Requirement: Notes and tags
An administrator or the owner SHALL set notes and tags on a server. Notes and tags SHALL be returned on reads and searchable through the server list.

#### Scenario: Notes saved
- **WHEN** the owner saves notes on a server
- **THEN** the notes appear on the server detail and list

#### Scenario: Tag filter
- **WHEN** the owner filters the server list by a tag
- **THEN** only servers carrying that tag appear
