# Proposal

## Why

The VM console uses noVNC, but users cannot send keyboard shortcuts the browser does not capture, and a dropped or failed VNC session replaces the console with an error and no way to restart the connection.

## What Changes

- Add VNC controls to the VM console: a shortcut menu sending Ctrl+Alt+Del, Ctrl+Alt+Backspace, Alt+Tab, and Ctrl+Shift+Esc; send-clipboard; and a fullscreen toggle.
- Add a Reconnect action in the VNC header and in the disconnected/error state that opens a fresh VNC session and reattaches noVNC.
- Leave the serial console, container console, and game server console unchanged.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `console`: add VNC session controls for shortcuts, clipboard, fullscreen, and reconnect.

## Impact

`frontend/src/features/servers/console.tsx`, `frontend/src/novnc.d.ts`, the console component tests, and `docs/agents/frontend.md`.
