# Servers Specification

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## Requirements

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

### Requirement: Servers persist across restarts
The system SHALL store servers durably so that a server created before a restart can be found by id afterwards, still referencing its owner and node, with its state and, when set, its provider id and failure reason.

#### Scenario: Server survives a restart
- **WHEN** a server is saved and the system restarts
- **THEN** the server can be found by id with the same owner, node, kind, state, and extras

### Requirement: Allocations persist and belong to one server
The system SHALL store port allocations per node, each with an ip and port, optionally bound to a server. Binding an allocation already bound to another server SHALL fail.

#### Scenario: Allocation bound and found
- **WHEN** an allocation is created on a node and bound to a server
- **THEN** the allocation can be found with its ip, port, and server

#### Scenario: Double binding rejected
- **WHEN** an allocation already bound to a server is bound to another server
- **THEN** the binding fails with a conflict error

### Requirement: Power actions leave a trace
The system SHALL store a record for every requested power action with the requesting user, the action, and its outcome, so the history of a server's power actions can be read later. A failed action record carries the error. Before a game server power action reaches its node, the worker SHALL send the server's current configuration to that node so the node can restore any missing state and Wings can sync the server.

#### Scenario: Action recorded with outcome
- **WHEN** a power action is requested and completes
- **THEN** its record shows the requesting user, the action, and the completed status

#### Scenario: Failed action carries the error
- **WHEN** a power action fails
- **THEN** its record shows the failed status and the error text

#### Scenario: Restart keeps the server running
- **WHEN** a restart is requested for a running server and the node accepts it
- **THEN** the server stays running and the power action record completes

#### Scenario: Game server restart after agent restart
- **WHEN** the node agent restarted and a restart is requested for a game server
- **THEN** the worker sends the server's configuration to the node before the power call and Wings syncs the server from the shim, so the server restarts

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

### Requirement: Server endpoints
`GET /servers` SHALL list the caller's servers (personal and organization-owned); administrators see all and may filter by owner, organization, tag, kind, and state. Create, read, update, and delete follow API conventions, with creation and deletion returning 202. The server detail SHALL expose rebuild, clone, resize, migrate, rescue, lock, hostname, root password, notes, tags, volumes, ISOs, and firewall as subresources governed by their capabilities.

#### Scenario: Owner sees only their servers
- **WHEN** two users each own a server and one lists servers
- **THEN** only that user's server appears

#### Scenario: Admin filters by organization
- **WHEN** an administrator lists servers filtered by an organization
- **THEN** only that organization's servers appear

#### Scenario: Lifecycle subresources exposed
- **WHEN** the owner opens a server
- **THEN** the lifecycle operations the owner has permission for are available on the detail

### Requirement: Power actions over HTTP
`POST /servers/{id}/power-actions` SHALL enqueue start, stop, restart, or kill and return 202; `GET /servers/{id}/power-actions` SHALL return the history.

#### Scenario: Power action accepted
- **WHEN** a valid action is posted for the caller's server
- **THEN** the response is 202 and the action appears in the history

#### Scenario: Invalid action rejected
- **WHEN** an action outside the set is posted
- **THEN** the response is 422 problem+json

### Requirement: Live stats endpoint
`GET /servers/{id}/stats/stream` SHALL stream instance stats over WebSocket, restricted to the server's owner or an administrator.

#### Scenario: Owner receives stats
- **WHEN** the owner opens a server's stats stream
- **THEN** stats messages keep arriving while it is open

#### Scenario: Stranger cannot stream
- **WHEN** a user who is neither owner nor admin opens a server's stats stream
- **THEN** the connection is refused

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

### Requirement: Server detail with power and charts
The server detail SHALL show the server's state, offer a dynamic power button group, and chart live stats. The shadcn ButtonGroup SHALL show equal-width neutral Start with a play icon when stopped, neutral Stop with a pause icon and Restart when running, and a destructive Kill while a stop is pending. The server header SHALL appear only on the Console page. State follows the API, never a client-side guess.

#### Scenario: Power from the detail screen
- **WHEN** the user presses Stop on a running server
- **THEN** the detail sends the stop request and shows Kill while the stop is pending, and reflects the stopped state once the API reports it

#### Scenario: Stopped server offers Start
- **WHEN** the user opens a stopped server
- **THEN** the power button group shows Start with a play icon

#### Scenario: Running server offers Stop and Restart
- **WHEN** the user opens a running server
- **THEN** the power button group shows Stop with a pause icon and Restart

#### Scenario: Shutting down server offers Kill
- **WHEN** a stop request for a running server is still pending
- **THEN** the power button group shows a destructive Kill button instead of Stop and Restart

#### Scenario: Header only on the Console page
- **WHEN** the user opens a server page other than Console
- **THEN** the page body has no server name, status badges, or power header, and the sidebar shows only the back link and page links

#### Scenario: Charts update live
- **WHEN** the Monitoring page is open for a running server
- **THEN** the chart gains points as the live series refreshes

### Requirement: The interface implements no business rule
The interface SHALL derive what it shows from API responses and SHALL NOT decide authorization, state transitions, or validation outcomes on its own.

#### Scenario: Refused action surfaces the API error
- **WHEN** the API refuses an action the interface offered
- **THEN** the interface shows the API's error instead of pretending the action succeeded

### Requirement: Lifecycle state transitions
A server SHALL allow lifecycle transitions between `running` or `stopped` and each of `rebuilding`, `cloning`, `migrating`, `resizing`, `rescuing`, and `restoring_backup`, and back to `running` or `stopped` respectively, as listed in the scenarios. Each transition SHALL be a method on the server entity and SHALL reject anything outside the set with a conflict.

#### Scenario: Rebuild round trip
- **WHEN** a running server is rebuilt and the node succeeds
- **THEN** its state goes `running → rebuilding → running`

#### Scenario: Migration round trip
- **WHEN** a stopped server is migrated and the destination succeeds
- **THEN** its state goes `stopped → migrating → stopped` on the new node

#### Scenario: Resize round trip
- **WHEN** a stopped server is resized and the node succeeds
- **THEN** its state goes `stopped → resizing → stopped`

### Requirement: Suspension
The owner or an administrator SHALL suspend a server, which stops the instance and marks it suspended; the owner or an administrator SHALL unsuspend it, which clears suspension and leaves the instance stopped until started. A suspended server SHALL refuse user power and lifecycle actions with 409. Suspension SHALL be recorded as an activity event.

#### Scenario: Suspend running server
- **WHEN** the owner suspends a running server
- **THEN** the instance stops and the server reports suspended

#### Scenario: Suspended server refuses power
- **WHEN** the owner tries to start a suspended server
- **THEN** the response is 409

#### Scenario: Unsuspend clears suspension
- **WHEN** the owner unsuspends a suspended server
- **THEN** the server reports not suspended and can be started

#### Scenario: Suspend pushes state to node
- **WHEN** the owner or an administrator suspends a server whose node is reachable
- **THEN** the node receives the suspended configuration and stops the instance

#### Scenario: Suspend during transfer refused
- **WHEN** the owner or an administrator suspends a server with an active transfer
- **THEN** the response is 409

#### Scenario: Suspension no-op
- **WHEN** the owner or an administrator suspends an already suspended server
- **THEN** the server stays suspended and no state change is recorded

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
The server detail interface SHALL offer routed sidebar pages for console, monitoring, activity, files, network, access control, schedules, databases, startup, backups, volumes and disks, settings, and rescue. Network combines firewall and allocations as stacked cards, volumes and disks include mounts, and Server settings includes the Notifications placeholder card. Controls the caller lacks permission for SHALL be hidden.

#### Scenario: Owner sees file browser
- **WHEN** the owner opens the files page
- **THEN** the current directory lists with actions for the owner's permissions

#### Scenario: Subuser sees limited controls
- **WHEN** a subuser without backup permission opens the server
- **THEN** the backups page link is absent

#### Scenario: Server pages are routes
- **WHEN** the owner opens files, schedules, databases, startup, volumes and disks, network, or settings
- **THEN** each opens at its own server route without a tab bar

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

### Requirement: Server lists by kind
The servers area SHALL split lists by server kind: `/servers/vms` lists virtual machines and `/servers/containers` lists containers, which are Wings game servers, and `/servers` SHALL redirect to `/servers/vms`. Each list SHALL request only its own kind, SHALL NOT render a kind column or kind filter, and its creation dialog SHALL fix the kind and omit the kind choice.

#### Scenario: Servers root redirects
- **WHEN** a user opens `/servers`
- **THEN** the virtual machines list opens

#### Scenario: Virtual machine list filters by kind
- **WHEN** a user opens the virtual machines list
- **THEN** the list requests servers with kind `vm` and creates new servers as virtual machines

#### Scenario: Container list filters by kind
- **WHEN** a user opens the containers list
- **THEN** the list requests servers of kind `game` and creates new containers from an egg on Wings

#### Scenario: Creation dialog omits the kind choice
- **WHEN** the user opens the creation dialog from either list
- **THEN** the dialog has no kind control and creates the list's kind

### Requirement: Container creation dialog
The container creation dialog SHALL offer Pelican's create-server fields with an Egg select, a Startup command select, and a Docker image select drawn from the selected egg, SHALL offer an Allocation select listing Automatic plus the free allocations of the selected node once a node is chosen, SHALL omit Template, ISO, Hostname, Plan, and IPv6, and SHALL create a kind `game` request carrying the chosen egg, startup command, image, and, when one is selected, allocation id.

#### Scenario: Container dialog asks the Pelican fields with an egg
- **WHEN** the user opens the creation dialog from the containers list
- **THEN** it shows Name, External ID, Node, Owner, Allocation, Egg, Startup command, Docker image, Cores, Memory MB, Disk GB, Swap, CPU threads, OOM killer, Allocation limit, Database limit, and Backup limit, and shows no Template, ISO, Hostname, Plan, or IPv6

#### Scenario: Allocation waits for a node
- **WHEN** no node is chosen in the container dialog
- **THEN** the Allocation select is disabled and shows `Pick a node first`

#### Scenario: Allocation options follow the node
- **WHEN** the user picks a node in the container dialog
- **THEN** the Allocation select lists Automatic and the free allocations of that node as displayed addresses

#### Scenario: Container creation sends the chosen allocation
- **WHEN** the user selects a free allocation in the container dialog and submits it
- **THEN** the request carries that allocation id

#### Scenario: Automatic allocation omits the allocation id
- **WHEN** the user leaves the Allocation select on Automatic and submits it
- **THEN** the request omits the allocation id

#### Scenario: Startup command and image follow the egg
- **WHEN** the user picks an egg in the container dialog
- **THEN** the Startup command options are that egg's startup commands and the Docker image options are that egg's images, each with its first option selected

#### Scenario: Container creation sends its egg and startup
- **WHEN** the user fills the container dialog and submits it
- **THEN** the request carries kind `game`, the chosen `egg_id`, `startup`, and `image`, and no template, ISO, hostname, plan, or IPv6

#### Scenario: Container creation requires an egg
- **WHEN** no egg is chosen in the container dialog
- **THEN** the Create action is disabled

### Requirement: Virtual machine creation dialog
The virtual machine creation dialog SHALL keep Name, Hostname, Node, Owner, Template, ISO, Plan, IPv6, and the resource fields, and SHALL NOT offer an Allocation select. Its Template options SHALL be VM templates only.

#### Scenario: Virtual machine dialog keeps the ISO field
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** it shows ISO, Hostname, Plan, and IPv6

#### Scenario: Virtual machine dialog lists only VM templates
- **WHEN** the user opens the Template select from the virtual machines list
- **THEN** it lists VM templates and omits container templates

#### Scenario: Virtual machine dialog omits the allocation select
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** no Allocation select appears

### Requirement: Server pages
The server detail SHALL present routed pages reached from a server-scoped sidebar: Console at the index, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, Server settings, and Rescue for virtual machines. Network SHALL combine Firewall and Allocations, Volumes & Disks SHALL include mounts, and Server settings SHALL carry the Notifications placeholder card for permitted administrators.

#### Scenario: Virtual machine pages
- **WHEN** a user opens a virtual machine
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, Server settings, and Rescue, and does not offer Containers, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Container pages
- **WHEN** a user opens a container
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, and Server settings, and does not offer Containers, Rescue, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Access Control replaces Subusers
- **WHEN** a user opens the server's Access Control page
- **THEN** the subuser list and management controls appear under the Access Control label

#### Scenario: Server pages follow server access
- **WHEN** a subuser lacks the permission for a server page
- **THEN** the page link and its controls are hidden

#### Scenario: Removed server pages are not offered
- **WHEN** a user opens a server
- **THEN** Firewall, Allocations, Mounts, Notifications, Transfers, and Webhooks are not offered as sidebar pages or routes

#### Scenario: Wrong kind returns to Console
- **WHEN** a container is opened at the Rescue route
- **THEN** the server's Console opens

### Requirement: Server access control
Access Control for a server SHALL show users and organizations in one table with Account, Type, and Permissions columns. The Type column SHALL show a User or Org badge with a matching icon. The owning user SHALL appear as a User row with the root permission when the server is user-owned, and the owning organization SHALL appear as an Org row with the root permission when organization-owned. Subusers SHALL appear as User rows with their permission counts.

#### Scenario: User owner and subusers show access
- **WHEN** a user opens the Access Control page of a user-owned server
- **THEN** one table shows the owning user with the User type and the root permission and each subuser with the User type and their permission count, and no organization row appears

#### Scenario: Organization owner shows root access
- **WHEN** a user opens the Access Control page of an organization-owned server
- **THEN** the same table shows the owning organization with the Org type and the root permission

### Requirement: Server subuser management
The owner or a permitted manager SHALL add subusers by email, edit their permissions, and remove them after confirmation. Adding or editing a subuser SHALL open a side sheet whose nested permission list groups the server permission catalog by area, shows each area's selected count, and offers a toggle-all checkbox per area.

#### Scenario: Add a subuser with grouped permissions
- **WHEN** a manager adds a subuser by email and selects permissions across area groups
- **THEN** the subuser is created with the selected server permissions and appears in the list

#### Scenario: Edit and remove a subuser
- **WHEN** a manager edits a subuser's permissions or removes a subuser and confirms
- **THEN** the change is saved through the subuser endpoint and the list reflects it

### Requirement: Server monitoring
The Monitoring page SHALL stack CPU, RAM, Disk usage, and Network in/out charts and SHALL offer the ranges in a shadcn `Select` labelled Time range with Monthly Average, Weekly Average, Hourly Average, Minute Average, and Second live view. The current values and charts SHALL come from the server's own instance stats stream, never from mock data or node-wide readings.

#### Scenario: Monitoring stacks the usage charts
- **WHEN** a user opens the server Monitoring page
- **THEN** CPU, RAM, Disk usage, and Network charts are stacked and the Time range Select offers all five ranges

#### Scenario: Monitoring reads the instance stats
- **WHEN** the server's stats stream reports its CPU, memory, disk, and network readings
- **THEN** the current values and charts show those readings and no node-wide values

#### Scenario: Selecting a range updates the charts
- **WHEN** the user chooses Second live view in the Time range Select
- **THEN** Second live view becomes the selected range and the charts show the live series

#### Scenario: Console is only the console
- **WHEN** a user opens a server's Console page
- **THEN** the console renders without usage charts or a specification summary

### Requirement: Server settings page
The Server settings page SHALL show a Server details card, an SFTP Credentials card, a to-be-constructed Notifications card for permitted administrators, and a Danger zone card in that order for both kinds, without tabs. The Notifications card appears only with `log list` and blurs its data rows under a To be constructed empty state. The Server details card edits the name, description, and tags; the Danger zone card suspends or deletes with confirmation.

#### Scenario: Server details card saves identity
- **WHEN** a user edits the name, description, and tags and saves
- **THEN** the page sends the name to the server endpoint and the description and tags to the notes endpoint, and the card shows the saved values

#### Scenario: Owner suspends and deletes the server
- **WHEN** the owner presses Suspend and then Delete in the Danger zone and confirms
- **THEN** the server is suspended through the suspend endpoint and deleted through the delete endpoint, and the interface returns to the server's kind list

#### Scenario: Admin-only clone stays off the settings page
- **WHEN** a non-administrator opens Server settings
- **THEN** no Clone or Migration controls appear

#### Scenario: Notifications placeholder sits between SFTP Credentials and Danger zone
- **WHEN** an administrator holding `log list` opens Server settings
- **THEN** the Server details, SFTP Credentials, Notifications, and Danger zone cards appear in that order, and the Notifications card keeps its header visible and shows a To be constructed empty state over the blurred data rows with no interactive webhook controls

#### Scenario: Notifications card hidden without log permission
- **WHEN** a caller without `log list` opens Server settings
- **THEN** the Notifications card and its webhooks request do not appear

### Requirement: SFTP credentials card
The SFTP Credentials card SHALL show IP, Username, and Password in three boxes, with a URL box below showing the sftp:// URL and a Connect to SFTP button on its side; values SHALL be blurred until credentials are generated. When credentials exist, the card SHALL mask the username and password by default, and a ButtonGroup in the card header SHALL hold a loop-icon Generate/Regenerate button and an eye-icon Show/Hide toggle.

#### Scenario: SFTP fields are blurred before generation
- **WHEN** a user opens Server settings and no SFTP credentials exist
- **THEN** the SFTP Credentials card shows blurred IP, Username, Password, and URL boxes and a Generate button in the card header ButtonGroup

#### Scenario: Stored credentials are masked until revealed
- **WHEN** SFTP credentials exist and the user opens Server settings
- **THEN** the username, password, and URL mask the username, the card shows a Connect to SFTP button and a card header ButtonGroup with Regenerate and Show/Hide, and the toggle shows and hides the username and password

#### Scenario: SFTP credentials regenerate with the same button
- **WHEN** the user presses Regenerate in the card header ButtonGroup
- **THEN** new credentials are requested through the same endpoint and the card keeps them masked

### Requirement: Server settings removals
Server settings SHALL NOT show Clone, Migration, Reinstall OS, Resize, Self-shutdown, Ownership, Files, Web terminal, Installers, Advanced configuration, CD-ROM/ISO, High availability, Console settings, hostname, or root password sections, and SHALL request no templates, plans, installers, files, applications, ISOs, HA, VNC, console sessions, volumes, disks, or backups.

#### Scenario: Removed sections are absent
- **WHEN** a user opens Server settings for a virtual machine or a container
- **THEN** the Server details, SFTP Credentials, and Danger zone cards appear, plus the Notifications placeholder card only when the caller holds `log list`, and none of the removed settings sections or their requests appear

### Requirement: Server Volumes & Disks page
The Volumes & Disks page SHALL show a server's volumes, disks, and mounts in one ResourceTable with name, kind, pool, size, and format columns, and SHALL let the user detach a volume. A caller with `mount.update` SHALL attach a mount from the header action and detach a mount with confirmation. Volumes and mounts SHALL be requested only for callers with full access or `mount.read`; disks only when the caller also holds `storage view`.

#### Scenario: Volumes, disks, and mounts listed together
- **WHEN** an administrator opens Volumes & Disks
- **THEN** the table shows each attached volume, disk, and mount with its kind, a Detach action on volumes, and a Detach action on mounts

#### Scenario: Mount attach and detach
- **WHEN** a caller with `mount.update` attaches a mount and then detaches it from its row actions
- **THEN** the mount is attached through the server mount endpoint and detached after confirmation

#### Scenario: Disks skipped without permission
- **WHEN** a caller without `storage view` opens Volumes & Disks
- **THEN** volumes and mounts are listed and no disks request is made

#### Scenario: Mount-only subuser
- **WHEN** a subuser holds only `mount.read` and opens Volumes & Disks
- **THEN** the page lists mounts and makes no volume or disk request

### Requirement: Server Backups page
The Backups page SHALL show the server's backups in a ResourceTable with type, status, created, and size columns and a Restore row action. A caller permitted to manage backups SHALL create a manual backup from a sheet that chooses a destination and backup type.

#### Scenario: Backup history and restore
- **WHEN** a user opens Backups and restores a backup from its row actions
- **THEN** the backup appears in the table and the restore endpoint is called

#### Scenario: Create a manual backup
- **WHEN** a permitted caller chooses a destination and submits the Create backup sheet
- **THEN** the backup is created for the server and the table refreshes

### Requirement: Server Network page
The Network page SHALL show the server's firewall rules and network allocations as stacked cards without tabs. The Firewall section SHALL render only for callers with full server access, and the Allocations section SHALL render only for callers with `allocation.read`. A caller holding either permission SHALL reach the page.

#### Scenario: Administrator sees both sections
- **WHEN** an administrator opens Network
- **THEN** the Firewall and Allocations cards appear stacked and the page has no tabs

#### Scenario: Allocation-only subuser sees allocations only
- **WHEN** a subuser holding `allocation.read` without full access opens Network
- **THEN** the Allocations section appears, the Firewall section and its firewall request do not appear, and allocation controls stay hidden without the allocation write permissions

### Requirement: Server firewall modes
The Firewall card on the Network page SHALL offer Simple and Advanced modes through a button group with icons and without tabs. Simple mode SHALL let an administrator add a port through an Add rule sheet with a port field and presets for SSH, Standard HTTP, Standard HTTPS, RDP, MySQL, and PostgreSQL. Disable firewall SHALL appear beside the mode button group in both modes and ask for an Are you sure? confirmation before clearing the firewall.

#### Scenario: Simple mode adds a port from a preset
- **WHEN** an administrator opens Add rule in Simple mode, picks the Standard HTTP preset, and submits
- **THEN** the sheet closes, the section saves an allow TCP rule from 0.0.0.0/0 to 0.0.0.0/0 on port 80, and the port is listed

#### Scenario: Simple mode sheet keeps the API refusal
- **WHEN** saving a port from the Add rule sheet fails
- **THEN** the sheet stays open and shows the API error

#### Scenario: Disable firewall sits beside the mode group
- **WHEN** an administrator opens Simple or Advanced mode
- **THEN** Simple and Advanced appear in one icon button group and Disable firewall appears beside it

#### Scenario: Simple mode disables the firewall
- **WHEN** an administrator chooses Disable firewall in Simple mode and confirms the Are you sure? dialog
- **THEN** the section clears the server's firewall rules and the ports table is empty

#### Scenario: Advanced mode disables the firewall
- **WHEN** an administrator chooses Disable firewall in Advanced mode and confirms the Are you sure? dialog
- **THEN** the section clears the server's firewall rules and the table is empty

### Requirement: Advanced firewall rule editing
Advanced mode in the Firewall section SHALL show Action, Source, Destination, Ports, and Protocol read-only with an Edit action. Edit SHALL switch the cells to inline editors with Action and Protocol as selects offering Allow, Deny, TCP, UDP, ICMP, and Any, and Save SHALL persist the rule list without a sheet. Add rule and Remove SHALL stage changes until Save.

#### Scenario: Advanced mode edits and saves a rule inline
- **WHEN** an administrator chooses Edit, changes a rule's Action, Source, and Protocol in the table, and chooses Save
- **THEN** the section sends the updated rule list without opening a sheet, Action and Protocol are selects, and the table returns to read-only

#### Scenario: Advanced mode stages adds and removes until Save
- **WHEN** an administrator chooses Edit, adds or removes rules, and chooses Save
- **THEN** no rule request is sent before Save and the table reflects the saved list after Save

### Requirement: Kind-specific server pages and VM guest address

A virtual machine's server sidebar and routes SHALL omit container-only Startup, Databases, and Network allocation pages, and the Server settings page SHALL omit the Wings SFTP credentials card for a virtual machine. A running VM's Console page SHALL show its guest IP address without a port, read from the node provider; it SHALL NOT show the panel allocation IP or allocation port.

#### Scenario: VM pages omit container-only entries

- **WHEN** a user opens a virtual machine
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, Server settings, and Rescue, and does not offer Startup, Databases, or Network

#### Scenario: VM route guards redirect container-only pages

- **WHEN** a user opens a VM at the Startup, Databases, or Network route
- **THEN** the server's Console opens instead

#### Scenario: Container pages remain available

- **WHEN** a user opens a container or game server
- **THEN** Startup, Databases, and Network remain available according to the caller's permissions

#### Scenario: VM Console page shows guest IP without a port

- **WHEN** the owner opens the Console page of a running VM with an Incus guest address
- **THEN** the Address field shows only the guest IP and no allocation port

#### Scenario: VM without a guest address

- **WHEN** the owner opens the Console page of a VM whose provider reports no guest address
- **THEN** the Address field shows a dash instead of the panel allocation IP

### Requirement: Server allocation display address
Server allocation views SHALL show the node's hostname instead of an unspecified allocation IP (`0.0.0.0` or `::`), appending the port unless port display is disabled.

#### Scenario: Wildcard allocation shows the node hostname
- **WHEN** a server allocation binds `0.0.0.0` on port `25565` on a node whose hostname is `host.docker.internal`
- **THEN** the server allocation view reports `host.docker.internal:25565`

#### Scenario: Wildcard allocation with hidden port
- **WHEN** a server allocation binding `0.0.0.0` disables port display
- **THEN** the server allocation view reports only the node hostname

#### Scenario: Explicit allocation IP stays unchanged
- **WHEN** a server allocation binds `10.0.0.5` on port `25565`
- **THEN** the server allocation view reports `10.0.0.5:25565`

### Requirement: Server allocation alias editing
A caller with allocation update access SHALL be able to set or clear an allocation's alias from the server Network page, and the server pages SHALL show the alias as the address host with the port when one is set.

#### Scenario: Alias set from the server Network page
- **WHEN** the owner edits an allocation alias to `play.example.com`
- **THEN** the allocation view stores `play.example.com` and the server Network page shows `play.example.com:25565`

#### Scenario: Blank alias clears the alias
- **WHEN** the owner submits a blank alias for an allocation that has one
- **THEN** the stored alias is cleared and the server pages show the resolved address alone

### Requirement: Server deletion reconciliation

The panel SHALL delete a server through the node agent naming the server's kind, and SHALL treat an instance the node reports as already absent as a successful node deletion. A normal deletion SHALL fail when the node returns another error; a force deletion SHALL remove the server record and report the node error in `node_error`. While deletion is in progress the server SHALL report the `deleting` state.

#### Scenario: Delete names the server kind

- **WHEN** the panel deletes a VM, container, or game server
- **THEN** the node agent receives the server's kind with the delete request

#### Scenario: Already deleted node instance is reconciled

- **WHEN** the node reports the server's instance as already absent during deletion
- **THEN** the deletion succeeds, the per-instance network and firewall state are removed, and the server record is removed

#### Scenario: Force delete reports the node error

- **WHEN** an administrator force-deletes a server whose node returns an error
- **THEN** the server record is removed and the response reports the node error in `node_error`

#### Scenario: Deleting server reports the deleting state

- **WHEN** a server deletion is in progress
- **THEN** the server reports the `deleting` state until deletion finishes

### Requirement: Observed instance lifecycle and reconciliation

The panel SHALL correlate each server with the node's observed instance lifecycle by provider id and operation id, keep the observed lifecycle separate from its own server status, and reconcile drift, orphans, and missing instances. A node report SHALL never mutate panel business rules directly.

#### Scenario: Observed lifecycle recorded

- **WHEN** a node reports an instance as installing, starting, running, stopping, stopped, failed, or restoring
- **THEN** the panel stores that observed lifecycle beside the server's own status

#### Scenario: Drift is re-issued with backoff

- **WHEN** the panel wants a server running, the node observes it stopped, and no operation is in flight
- **THEN** the panel records the drift and re-issues the desired action with backoff

#### Scenario: Orphan is listed, not adopted

- **WHEN** a node reports an instance the panel has no server for
- **THEN** the panel lists it as an orphan and does not adopt it automatically

#### Scenario: Missing instance becomes an error

- **WHEN** a node reports ready and a panel server's provider id is absent
- **THEN** the panel marks that server missing or in error

#### Scenario: Node report cannot change ownership

- **WHEN** a node report names a server the node does not own
- **THEN** the panel ignores the report

### Requirement: Node restart resynchronizes server state

When a node reports a new boot id, the panel SHALL request a full snapshot and mark operations interrupted by the restart as failed with an `interrupted_by_restart` reason while keeping suspended and failed states.

#### Scenario: New boot id requests a snapshot

- **WHEN** a node reconnects with a new boot id
- **THEN** the panel discards the old revision chain and requests a full observed-state snapshot

#### Scenario: Interrupted operation fails

- **WHEN** a server was creating, installing, or restoring when the node restarted
- **THEN** the panel marks that operation failed with an interrupted-by-restart reason

#### Scenario: Suspended and failed states remain

- **WHEN** a node restarts while a server is suspended or failed
- **THEN** the panel keeps that state
