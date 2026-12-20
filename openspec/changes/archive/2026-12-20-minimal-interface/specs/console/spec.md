# Spec Delta

## MODIFIED Requirements

### Requirement: In-browser terminal
The server detail SHALL present the console on the Console page at the server index, filling the available page width and height, with a details grid, the power actions in the page header, and a console panel attached to the console WebSocket and noVNC for VMs with a VNC/Serial switch. The page SHALL replay recent output when a console connects, support command submission with in-page history, apply console row and font preferences, show socket errors, and copy or download the output.

#### Scenario: Typing reaches the instance
- **WHEN** the user types in the Console page of a running server
- **THEN** the instance's echo of that input is rendered in the terminal

#### Scenario: VM console renders video
- **WHEN** the user opens the Console page of a running VM
- **THEN** the VM's graphical console renders through noVNC and input reaches it

#### Scenario: VM serial console switch
- **WHEN** the user switches a VM's Console page from VNC to Serial
- **THEN** the terminal attaches to the console WebSocket and typed input reaches it

#### Scenario: VM placeholder
- **WHEN** the user opens the Console page of a VM whose console cannot be attached (not running or unsupported)
- **THEN** the page shows a placeholder stating the VM console is not available

#### Scenario: Container console at the server index
- **WHEN** the user opens a container's server index
- **THEN** the terminal is attached to the console WebSocket

#### Scenario: Console fills the server page
- **WHEN** the user opens the Console page of a running server
- **THEN** the terminal fills the available page width and height and grows with the window

#### Scenario: Console page shows the server details
- **WHEN** the user opens a server's Console page
- **THEN** the page shows the server's name, status, primary address, CPU, memory, and disk above the console panel, with the power actions in the page header

#### Scenario: Console output copied or downloaded
- **WHEN** the console has received output and the user copies or downloads it
- **THEN** the clipboard holds the console output and the download saves the same text as a log file

#### Scenario: Console keeps recent output across a reload
- **WHEN** a console has received output and the user reloads the page or opens the console again
- **THEN** the new connection shows the recent output before the live stream continues

#### Scenario: Command history and preferences
- **WHEN** the user submits a command and opens the Console page with configured rows
- **THEN** the command appears in the console, history recalls it, and the terminal opens with the configured rows

#### Scenario: Console socket failure shown
- **WHEN** the console WebSocket closes unexpectedly
- **THEN** an error banner explains the failure with a troubleshooting link
