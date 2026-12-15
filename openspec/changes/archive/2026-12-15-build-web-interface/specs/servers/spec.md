# Spec Delta

## Purpose

Server instances — VMs, containers, and game servers — that users create and control through the panel.

## ADDED Requirements

### Requirement: Server list and creation
The interface SHALL list the user's servers with their state, and offer a creation dialog that names the node, kind, and resources. A created server appears in the list in the provisioning state and updates to running as provisioning completes.

#### Scenario: Create through the interface
- **WHEN** the user fills the creation dialog and submits it
- **THEN** the server appears in the list and becomes running without a manual refresh

#### Scenario: Only own servers listed
- **WHEN** a regular user opens the server list
- **THEN** only their servers appear

### Requirement: Server detail with power and charts
The server detail SHALL show the server's state, offer start, stop, restart, and kill, and chart live stats from the stats stream while the page is open. State shown follows the API, never a client-side guess.

#### Scenario: Power from the detail screen
- **WHEN** the user presses stop on a running server
- **THEN** the detail reflects the stop once the API reports it

#### Scenario: Charts update live
- **WHEN** the detail screen is open for a running server
- **THEN** the chart gains points as stats arrive

### Requirement: The interface implements no business rule
The interface SHALL derive what it shows from API responses and SHALL NOT decide authorization, state transitions, or validation outcomes on its own.

#### Scenario: Refused action surfaces the API error
- **WHEN** the API refuses an action the interface offered
- **THEN** the interface shows the API's error instead of pretending the action succeeded
