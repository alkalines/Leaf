# Tasks

## 1. Disclosure motion

- [x] 1.1 Add the `--ease-out-strong` easing token and give `SidebarGroup` a 200ms `grid-template-rows` and opacity transition plus the chevron rotation, all removed under reduced motion; verify in the browser that the computed transition and the mid-transition frame match.

## 2. Intent preloading

- [x] 2.1 Set `defaultPreload: "intent"` on the router and verify in a production build that hovering a sidebar link requests the route chunk before the click.

## 3. Docs and verification

- [x] 3.1 Record the disclosure exception in `docs/agents/interface-design.md`, then run `bun run lint`, the frontend tests, `bun run build`, and `openspec validate --all --strict`.
