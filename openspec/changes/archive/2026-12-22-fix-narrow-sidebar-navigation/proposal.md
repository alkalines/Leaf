## Why

On narrow screens the sidebar becomes a strip above the content that scrolls sideways, but an open category still stacks its links vertically inside that strip. With the Settings category open at 390px, the navigation is 304px tall and mostly empty, and the sticky sidebar covers 518px of an 844px screen.

## What Changes

- On narrow screens an open category shows its links inline after its button, so the navigation stays one row and scrolls sideways.
- Desktop navigation is unchanged.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `interface`: sidebar navigation on narrow screens.

## Impact

- `SidebarGroup` in `frontend/src/components/interface/sidebar.tsx`, used by the normal and administration shells.
- No API, backend, or data changes.
