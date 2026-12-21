# Design

## Context

See `proposal.md` - Why. `frontend/src/features/servers/console.tsx` creates one noVNC `RFB` client inside an effect keyed by server, kind, mode, and running state. The RFB client is local to that effect, so header controls cannot reach it, and a disconnect sets an error string that unmounts the host element.

## Goals / Non-Goals

**Goals:**
- Reach the active noVNC client from the console header.
- Reattach cleanly after a failure or disconnect with a fresh session password.
- Keep the serial, container, and game console paths unchanged.

**Non-Goals:**
- Unbounded automatic reconnect beyond the 10-retry budget.
- VNC keymap and VNC password settings UI.
- Changing the panel or node VNC protocol.

## Decisions

- **Keep the RFB client in a ref.** The effect stores the active `RFB` instance in a React ref and clears it on cleanup. Shortcut, clipboard, and fullscreen actions call the ref, so they never recreate the connection.
- **Automatic reconnect with an attempt counter.** A `vncAttempt` state value is part of the effect dependency list. On disconnect or open failure the effect counts the failure against a 10-retry budget, shows a reconnecting status, disables both Reconnect buttons, and schedules the next attempt after 3 seconds. Before each attempt it clears the error so the host element remounts; a successful noVNC `connect` event resets the budget and re-enables the buttons. After the tenth failed retry the budget is exhausted and both Reconnect buttons are enabled; manual Reconnect resets the budget and increments the counter.
- **Use noVNC's own keyboard API.** Ctrl+Alt+Del calls `sendCtrlAltDel()`. Other chords call `sendKey(keysym, code, down)` for each key down and release in reverse order, using X11 keysyms and DOM key codes. Clipboard uses `navigator.clipboard.readText()` followed by `clipboardPasteFrom(text)`.
- **Fullscreen the console container.** The host container calls `requestFullscreen()` and `document.exitFullscreen()`; noVNC scales its viewport to the container.
- **Header placement.** The VM console header is a three-column grid so the VNC/Serial Select sits in the true horizontal center and the active mode's action ButtonGroup aligns to the right side (Shortcuts, Clipboard, Fullscreen, Reconnect for VNC; Copy and Download for Serial), with every button showing its visible label. The header Reconnect button is hidden while noVNC reports the session connected; the error placeholder also carries a Reconnect button.

## Risks / Trade-offs

- [Clipboard permission denied] → show a toast error and leave the session untouched.
- [Fullscreen unsupported by the browser or test DOM] → the action is a no-op and does not break the console.
- [Reconnect races an in-flight attach] → the disposed flag and effect cleanup disconnect the old client before the new attach starts.
