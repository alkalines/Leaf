# Spec Delta

## ADDED Requirements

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
The container creation dialog SHALL offer Pelican's create-server fields with an Egg select, a Startup command select, and a Docker image select drawn from the selected egg, SHALL omit Template, ISO, Hostname, Plan, and IPv6, and SHALL create a kind `game` request carrying the chosen egg, startup command, and image.

#### Scenario: Container dialog asks the Pelican fields with an egg
- **WHEN** the user opens the creation dialog from the containers list
- **THEN** it shows Name, External ID, Node, Owner, Egg, Startup command, Docker image, Cores, Memory MB, Disk GB, Swap, CPU threads, OOM killer, Allocation limit, Database limit, and Backup limit, and shows no Template, ISO, Hostname, Plan, or IPv6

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
The virtual machine creation dialog SHALL keep Name, Hostname, Node, Owner, Template, ISO, Plan, IPv6, and the resource fields. Its Template options SHALL be VM templates only.

#### Scenario: Virtual machine dialog keeps the ISO field
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** it shows ISO, Hostname, Plan, and IPv6

#### Scenario: Virtual machine dialog lists only VM templates
- **WHEN** the user opens the Template select from the virtual machines list
- **THEN** it lists VM templates and omits container templates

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
The Monitoring page SHALL stack CPU, RAM, Disk usage, and Network in/out charts and SHALL offer the ranges in a shadcn `Select` labelled Time range with Monthly Average, Weekly Average, Hourly Average, Minute Average, and Second live view. The server sidebar SHALL show four live usage tiles below the server name, status, and power controls whose values match the Monitoring page's live view.

#### Scenario: Monitoring stacks the usage charts
- **WHEN** a user opens the server Monitoring page
- **THEN** CPU, RAM, Disk usage, and Network charts are stacked and the Time range Select offers all five ranges

#### Scenario: Selecting a range updates the charts
- **WHEN** the user chooses Second live view in the Time range Select
- **THEN** Second live view becomes the selected range and the charts show the live series

#### Scenario: Sidebar tiles match the live view
- **WHEN** a user compares a sidebar usage tile with the Monitoring page's live value
- **THEN** both show the same value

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

## MODIFIED Requirements

### Requirement: Server list and creation
The interface SHALL list the user's servers with their state in a virtual machines list and a containers list, and offer a creation dialog that names the node and resources for the list's kind. A created server appears in the list in the provisioning state and updates to running as provisioning completes.

#### Scenario: Create through the interface
- **WHEN** the user fills the creation dialog and submits it
- **THEN** the server appears in the list and becomes running without a manual refresh

#### Scenario: Only own servers listed
- **WHEN** a regular user opens a server list
- **THEN** only their servers appear

### Requirement: Server detail with power and charts
The server detail SHALL show the server's state, offer a dynamic power button group, and chart live stats. The shadcn ButtonGroup SHALL show equal-width neutral Start with a play icon when stopped, neutral Stop with a pause icon and Restart when running, and a destructive Kill while a stop is pending. The server header SHALL appear only on the Console page; the sidebar SHALL show the power group below the name and above the usage tiles. State follows the API, never a client-side guess.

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
- **THEN** the page body has no server name, status badges, or power header, and the sidebar keeps the name, status, and power button group

#### Scenario: Charts update live
- **WHEN** the Monitoring page is open for a running server
- **THEN** the chart gains points as the live series refreshes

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
