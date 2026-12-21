## Why

Expanding a sidebar category swaps its links in and out instantly, with no transition, and the chevron flips without motion, so the links appear to teleport. Navigating from a sidebar link also waits for the route's code chunk the first time a screen opens: about 60ms in a production build, and several hundred milliseconds in the dev server, which renders in development mode.

## What Changes

- Sidebar categories reveal and hide their links with a short height and opacity transition, and the chevron rotates with the same timing. Reduced-motion users get the instant state change.
- The interface motion rule gains this one exception: a disclosure that reveals content in place may animate its height and rotate its chevron. Everything else stays color and opacity only.
- The router preloads a route when the pointer rests on or focuses its link, so the first click on a screen does not wait for its code chunk.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `interface`: the motion rule allows the sidebar category disclosure transition, and sidebar navigation preloads its destination on intent.

## Impact

- Frontend only: `SidebarGroup`, the theme easing token in `index.css`, and the router options in `main.tsx`.
- `docs/agents/interface-design.md` records the disclosure exception and its timing.
- No API or backend change.
