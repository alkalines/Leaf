# Spec Delta

## MODIFIED Requirements

### Requirement: Server-scoped navigation
Opening a server SHALL replace the sidebar with a server-scoped navigation: the brand home link, a link back to the server's kind list, the server name and status, a dynamic power button group, four live usage tiles, the server's page links filtered by kind and the caller's server access, and the account and organization menu. Server pages SHALL be routes filtered by the caller's server access, not tabs.

#### Scenario: Virtual machine sidebar
- **WHEN** a user opens a virtual machine
- **THEN** the sidebar shows Console, Monitoring, Activity Log, Access Control, Files, Schedules, Volumes & Disks, Backups, Server settings, and Rescue, does not show Startup, Databases, Network, Containers, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks, and shows the power button group and four usage tiles below the name and status

#### Scenario: Container sidebar
- **WHEN** a user opens a container
- **THEN** the sidebar shows Console, Monitoring, Activity Log, Network, Access Control, Files, Schedules, Databases, Startup, Volumes & Disks, Backups, and Server settings, and does not show Containers, Rescue, Firewall, Allocations, Mounts, Notifications, Transfers, or Webhooks

#### Scenario: Pages follow server access
- **WHEN** a subuser lacks a page's server permission
- **THEN** that page link is not offered and its controls are hidden

#### Scenario: No separate firewall, allocation, notification, or transfer pages
- **WHEN** a user opens any server
- **THEN** Firewall, Allocations, Mounts, Notifications, Transfers, and Webhooks are not offered in the sidebar; firewall and allocations appear in Network, mounts in Volumes & Disks, and notifications in Server settings

#### Scenario: Global links removed from the server sidebar
- **WHEN** a user opens any server
- **THEN** Servers and Settings are not shown in the server sidebar, and the account and organization menu remains at the bottom

#### Scenario: Power controls sit above usage tiles
- **WHEN** a user opens any server
- **THEN** the power button group appears below the server name and status and above the four usage tiles

#### Scenario: Usage tiles follow the live view
- **WHEN** a user opens any server
- **THEN** CPU, RAM, Disk usage, and Network in/out tiles appear below the power button group and show the same values as the Monitoring page's live view

#### Scenario: Server pages are routes
- **WHEN** a user opens a server's Files, Network, or Server settings page
- **THEN** the page renders at its own route without a tab bar

#### Scenario: Wrong kind route returns to Console
- **WHEN** a container is opened at the Rescue route or a virtual machine is opened at Startup, Databases, or Network
- **THEN** the server's Console opens

## ADDED Requirements

### Requirement: Failure reason in the server sidebar
The server-scoped sidebar SHALL show the server's recorded failure reason as destructive status text below the name and status and above the power button group whenever the server carries one, and SHALL show no failure-reason text when it carries none.

#### Scenario: Failure reason shown in the sidebar
- **WHEN** a user opens a server that carries a failure reason
- **THEN** the sidebar shows that reason below the name and status and above the power button group

#### Scenario: No failure reason shown when absent
- **WHEN** a user opens a server that carries no failure reason
- **THEN** the sidebar shows no failure-reason text
