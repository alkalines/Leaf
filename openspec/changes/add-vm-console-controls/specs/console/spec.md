# Spec Delta

## ADDED Requirements

### Requirement: Console header controls
For a VM, the console header SHALL center a VNC/Serial Select in the middle of the header and align the active mode's actions to the right side in a ButtonGroup. VNC shows named Shortcuts, Clipboard, Fullscreen, and Reconnect buttons; Serial shows named Copy and Download buttons.

#### Scenario: VNC mode header
- **WHEN** the user opens the Console page of a VM in VNC mode
- **THEN** the header shows a centered VNC/Serial Select set to VNC and a right-aligned VNC action ButtonGroup with Shortcuts, Clipboard, Fullscreen, and Reconnect labels

#### Scenario: Serial mode header
- **WHEN** the user selects Serial in the VNC/Serial Select
- **THEN** the header shows the Select set to Serial and a right-aligned ButtonGroup with Copy and Download labels

### Requirement: VNC session controls
A VM's VNC console SHALL offer a shortcut menu that sends Ctrl+Alt+Del, Ctrl+Alt+Backspace, Alt+Tab, and Ctrl+Shift+Esc to the guest, send the browser clipboard text to the guest, toggle fullscreen, and reconnect. Reconnect SHALL open a fresh VNC session and attach noVNC again, SHALL be offered both in the VNC header and when the connection is lost or fails, and SHALL be hidden while the VNC session is connected.

#### Scenario: Shortcut sent to the guest
- **WHEN** the user opens the shortcut menu in a connected VM VNC console and chooses Ctrl+Alt+Del
- **THEN** the VNC client sends the Ctrl+Alt+Del key chord to the guest

#### Scenario: Reconnect hidden while connected
- **WHEN** a VM's VNC session connects
- **THEN** the header Reconnect button is hidden

#### Scenario: Clipboard sent to the guest
- **WHEN** the user activates send clipboard while the VNC console is connected
- **THEN** the browser clipboard text is pasted into the guest through the VNC client

#### Scenario: Fullscreen toggled
- **WHEN** the user activates fullscreen on the VNC console
- **THEN** the console container enters fullscreen, and activating it again leaves fullscreen

#### Scenario: Reconnect after a dropped session
- **WHEN** the VNC connection closes unexpectedly and the user activates Reconnect
- **THEN** the console opens a fresh VNC session and attaches noVNC to it

#### Scenario: Reconnect after a failed session
- **WHEN** opening the VNC session fails and the user activates Reconnect
- **THEN** the console requests a new VNC session and shows the console again when it succeeds

### Requirement: VNC automatic reconnect
When a VM's VNC session disconnects or fails to open, the console SHALL retry automatically up to 10 times at 3-second intervals (30 seconds total). While retrying, both reconnect buttons SHALL be disabled; after the retry budget is exhausted, both SHALL be enabled for manual reconnect.

#### Scenario: Dropped session retried automatically
- **WHEN** a VM's VNC session disconnects unexpectedly
- **THEN** the console shows a reconnecting status, disables both reconnect buttons, and opens a fresh VNC session after 3 seconds

#### Scenario: Retry budget exhausted
- **WHEN** ten automatic VNC retries fail
- **THEN** automatic retries stop and both the header and error-state Reconnect buttons are enabled

#### Scenario: Manual reconnect resets the retry budget
- **WHEN** the user activates a Reconnect button after the retry budget is exhausted
- **THEN** the console opens a fresh VNC session and disables both reconnect buttons while a new ten-retry budget runs

## MODIFIED Requirements

### Requirement: In-browser terminal
The server detail SHALL present the console on the Console page at the server index, filling the available page width and height, with a details grid, the power actions in the page header, and a console panel attached to the console WebSocket and noVNC for VMs with a VNC/Serial select. The page SHALL replay recent output when a console connects, support command submission with in-page history, apply console row and font preferences, show socket errors, and copy or download the output.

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
