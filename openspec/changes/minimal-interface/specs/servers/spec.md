# Spec Delta

## ADDED Requirements

### Requirement: Server lists by kind
The servers area SHALL split lists by server kind: `/servers/vms` lists virtual machines and `/servers/containers` lists containers, and `/servers` SHALL redirect to `/servers/vms`. Each list SHALL request only its own kind, SHALL NOT render a kind column or kind filter, and its creation dialog SHALL fix the kind and omit the kind choice.

#### Scenario: Servers root redirects
- **WHEN** a user opens `/servers`
- **THEN** the virtual machines list opens

#### Scenario: Virtual machine list filters by kind
- **WHEN** a user opens the virtual machines list
- **THEN** the list requests servers with kind `vm` and creates new servers as virtual machines

#### Scenario: Container list filters by kind
- **WHEN** a user opens the containers list
- **THEN** the list requests servers with kind `container` and creates new servers as containers

#### Scenario: Creation dialog omits the kind choice
- **WHEN** the user opens the creation dialog from either list
- **THEN** the dialog has no kind control and creates the list's kind

### Requirement: Server pages
The server detail SHALL present its pages as routes reached from a server-scoped sidebar: Console at the server index, Monitoring, Activity Log, Firewall, Access Control, Server settings, plus Rescue for virtual machines. A container SHALL NOT have a Containers page. Access Control SHALL replace the Subusers label, and a kind-only page opened on the wrong kind SHALL return to the server's Console.

#### Scenario: Virtual machine pages
- **WHEN** a user opens a virtual machine
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Firewall, Access Control, Server settings, and Rescue, and does not offer Containers

#### Scenario: Container pages
- **WHEN** a user opens a container
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Firewall, Access Control, and Server settings, and does not offer Containers or Rescue

#### Scenario: Access Control replaces Subusers
- **WHEN** a user opens the server's Access Control page
- **THEN** the subuser list and management controls appear under the Access Control label

#### Scenario: Wrong kind returns to Console
- **WHEN** a container is opened at the Rescue route
- **THEN** the server's Console opens

### Requirement: Server access control
Access Control for a server SHALL show access from both Users and Organizations. The owning user SHALL appear in the Users section with the root permission when the server is user-owned, and the owning organization SHALL appear in the Organizations section with the root permission when organization-owned. Subusers SHALL appear in the Users section with their permission counts.

#### Scenario: User owner and subusers show access
- **WHEN** a user opens the Access Control page of a user-owned server
- **THEN** the Users section shows the owning user with the root permission and each subuser with their permission count, and the Organizations section shows no organization access

#### Scenario: Organization owner shows root access
- **WHEN** a user opens the Access Control page of an organization-owned server
- **THEN** the Organizations section shows the owning organization with the root permission

### Requirement: Server subuser management
The owner or a permitted manager SHALL add subusers by email, edit their permissions, and remove them after confirmation. Adding or editing a subuser SHALL open a side sheet whose nested permission list groups the server permission catalog by area, shows each area's selected count, and offers a toggle-all checkbox per area.

#### Scenario: Add a subuser with grouped permissions
- **WHEN** a manager adds a subuser by email and selects permissions across area groups
- **THEN** the subuser is created with the selected server permissions and appears in the list

#### Scenario: Edit and remove a subuser
- **WHEN** a manager edits a subuser's permissions or removes a subuser and confirms
- **THEN** the change is saved through the subuser endpoint and the list reflects it

### Requirement: Server ownership transfer placeholder
Server Settings SHALL show ownership transfer between users and organizations as a to-be-constructed area with no API calls or controls until the transfer flow lands.

#### Scenario: Ownership transfer is inert
- **WHEN** an administrator opens Server settings
- **THEN** the Ownership section renders a to-be-constructed empty state without a transfer form or request

### Requirement: Server monitoring
The Monitoring page SHALL stack CPU, RAM, Disk usage, and Network in/out charts and SHALL offer a range selector with Monthly Average, Weekly Average, Hourly Average, Minute Average, and Second live view. The server sidebar SHALL show four live usage tiles below the server name and status whose values match the Monitoring page's live view.

#### Scenario: Monitoring stacks the usage charts
- **WHEN** a user opens the server Monitoring page
- **THEN** CPU, RAM, Disk usage, and Network charts are stacked and the range selector offers all five ranges

#### Scenario: Selecting a range updates the charts
- **WHEN** the user selects Second live view
- **THEN** Second live view becomes the selected range and the charts show the live series

#### Scenario: Sidebar tiles match the live view
- **WHEN** a user compares a sidebar usage tile with the Monitoring page's live value
- **THEN** both show the same value

#### Scenario: Console is only the console
- **WHEN** a user opens a server's Console page
- **THEN** the console renders without usage charts or a specification summary

### Requirement: Server settings sections
The server settings page SHALL stack the common sections Identity, Reinstall OS, Clone, Resize, Lock and suspension, Ownership, Migration, Self-shutdown, Volumes, Backups, and Tools, and for virtual machines SHALL also show Advanced configuration, CD-ROM/ISO, High availability, and Console settings. Reinstall OS and the root password form SHALL appear for both kinds.

#### Scenario: Server settings stacks sections
- **WHEN** a user opens Server settings for a virtual machine
- **THEN** Identity, Reinstall OS, Clone, Resize, Lock and suspension, Ownership, Migration, Self-shutdown, Volumes, Backups, Tools, Advanced configuration, CD-ROM/ISO, High availability, and Console settings appear as stacked sections without tabs

#### Scenario: Container settings omit VM sections
- **WHEN** a user opens Server settings for a container
- **THEN** Advanced configuration, CD-ROM/ISO, High availability, and Console settings are absent

#### Scenario: Reinstall OS and root password stay common
- **WHEN** a user opens Server settings
- **THEN** Reinstall OS and the root password form appear in the common sections for both kinds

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
The server detail SHALL show the server's state, offer start, stop, restart, and kill, and chart live stats on the Monitoring page. State shown follows the API, never a client-side guess.

#### Scenario: Power from the detail screen
- **WHEN** the user presses stop on a running server
- **THEN** the detail reflects the stop once the API reports it

#### Scenario: Charts update live
- **WHEN** the Monitoring page is open for a running server
- **THEN** the chart gains points as the live series refreshes
