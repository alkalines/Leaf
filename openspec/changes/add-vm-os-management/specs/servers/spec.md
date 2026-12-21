# Spec Delta

## MODIFIED Requirements

### Requirement: Virtual machine creation dialog
The virtual machine creation dialog SHALL keep Name, Hostname, Node, Owner, Operating system, ISO, Plan, IPv6, and the resource fields, and SHALL NOT offer an Allocation select. Its Operating system options SHALL be VM templates only, the choice SHALL be required, and the request SHALL send `template_id` with no fixed image.

#### Scenario: Virtual machine dialog keeps the ISO field
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** it shows ISO, Hostname, Plan, and IPv6

#### Scenario: Virtual machine dialog lists only VM templates
- **WHEN** the user opens the Operating system select from the virtual machines list
- **THEN** it lists VM templates and omits container templates

#### Scenario: Virtual machine creation requires an operating system
- **WHEN** no Operating system is chosen in the virtual machine dialog
- **THEN** the Create action is disabled

#### Scenario: Virtual machine dialog omits the allocation select
- **WHEN** the user opens the creation dialog from the virtual machines list
- **THEN** no Allocation select appears

### Requirement: Server pages
The server detail SHALL present routed pages reached from a server-scoped sidebar: Console at the index, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, Server settings, Rescue and Operating system for virtual machines. Network SHALL combine Firewall and Allocations, Volumes & Disks SHALL include mounts, and Server settings SHALL carry the Notifications placeholder card for permitted administrators.

#### Scenario: Virtual machine pages
- **WHEN** a user opens a virtual machine
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, Server settings, Rescue, and Operating system, and does not offer Containers, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Container pages
- **WHEN** a user opens a container
- **THEN** the sidebar offers Console, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, and Server settings, and does not offer Containers, Rescue, Operating system, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Operating system page offers reinstall and root password
- **WHEN** the owner opens the Operating system page of a running VM
- **THEN** the page shows the current OS and reinstall count, a reinstall form with an OS template and root password, and a root password change form

#### Scenario: Reinstall asks for confirmation
- **WHEN** the owner submits the reinstall form
- **THEN** a confirmation dialog asks before the server sends the rebuild request, and confirming sends the selected template name and root password

#### Scenario: Root password change requires a running server
- **WHEN** the owner opens the Operating system page of a stopped VM
- **THEN** the root password change action is disabled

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
- **WHEN** a container is opened at the Rescue or Operating system route
- **THEN** the server's Console opens
