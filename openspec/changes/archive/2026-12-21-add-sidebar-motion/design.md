## Context

`SidebarGroup` already toggles between `grid-rows-[0fr]` and `grid-rows-[1fr]` with an opacity change, but no transition is declared, so the state flips instantly. Measured on the admin shell: toggling a category takes about 10ms with a `0s` transition; navigating between admin screens took 70–370ms in the dev server and 20–80ms in a production build, with no API or module requests on repeat visits. The remaining production delay is the first visit to a route, which loads its lazily split chunk on click.

## Goals / Non-Goals

**Goals:**
- Make the category reveal legible without slowing navigation.
- Remove the first-visit chunk wait on sidebar navigation.

**Non-Goals:**
- Page transitions between routes, staggered link entrances, or motion elsewhere in the interface.
- Dev-server render speed, which comes from React development mode and StrictMode double rendering.

## Decisions

### Disclosure transition
The category animates `grid-template-rows` and `opacity` for 200ms with a strong ease-out curve `cubic-bezier(0.23, 1, 0.32, 1)`, exposed as the `--ease-out-strong` theme token (`ease-out-strong` utility). Grid row interpolation is the accepted height technique for an accordion that has no transform equivalent. The chevron rotates with the same duration and curve; its line carries the `interface-style: allowed` escape because it is the one sanctioned transform transition. `motion-reduce:transition-none` removes all three. Frequency is tens of times a day, so the duration stays short and there is no stagger; the purpose is spatial consistency (the links visibly come from the category).

### Intent preloading
`createRouter` sets `defaultPreload: "intent"`, which preloads a route's chunk and `beforeLoad` guards when a link is hovered or focused. The guards read the session from the shared query cache, so preloading adds no extra session requests within the stale window.

## Risks / Trade-offs

- Height interpolation can stutter with very long categories → the longest category has nine links, well within a 200ms reveal.
- Intent preloading downloads chunks the user may not open → chunks are small and cached afterwards.
