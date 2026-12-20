# Design

## Terminal lifecycle

The xterm terminal is created from the host element while the terminal view is active and disposed only when the view unmounts, the server id changes, or the terminal preferences change. The console WebSocket lives in its own effect keyed on `running`; stopping the server closes the socket and disposes the typed-input handler but leaves the terminal instance and its buffer untouched.

The stopped view keeps the terminal host mounted and overlays the start placeholder only when the server is not running and no output has been written in the current view. Output tracking moves to component state so the overlay hides as soon as a frame arrives, and remains hidden after a stop.

## Restart behavior

A `wasRunning` ref detects a transition from stopped to running. On that transition the component clears the terminal buffer and resets the output text before opening the new socket, matching the previous behavior of starting with fresh output while avoiding duplicated replay after a stop.

## Tradeoffs

- The terminal exists even before a stopped server has ever connected in the current view; the placeholder overlay covers it so the user sees the same empty state.
- Reloading a stopped server still shows the placeholder because no socket is open; replaying persisted history without a connection remains out of scope.
