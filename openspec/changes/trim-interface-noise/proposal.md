## Why

After `refine-interface-density`, a second pass over the captured screens found noise that change left in place: more than 200 helper texts, most of them restating a title; empty tables that still show page-size controls; ten administration links that open "To be constructed"; and values repeated on the Console page. It also found a contrast defect: the default brand color is dark navy and is applied unchanged to the dark theme, so primary buttons fade into the background and the audit "success" label is invisible.

## What Changes

- Brand colors that are too close to the active theme's background render in a readable shade of the same hue. Audit outcomes and active states use the success color.
- Page headers, settings groups, and form sheets no longer carry a description. A sheet that acts on a record names the record. Settings rows keep a description only for a unit, a limit, or a non-obvious effect.
- Limits & Security lists its rate limits under shared Action, Limit, and Period headings.
- Empty tables hide the pagination footer.
- The Console page shows one details strip, omits live readings while the server is stopped, and does not repeat the name and status in the console header.
- Navigation drops Monitoring, Firewalls, Webhooks, API Credentials, Containers, and Billing until their screens are built. Their routes stay reserved and inert.
- SFTP credentials and placeholders lose their nested boxes, Organizations offers Create organization once, and node detail collapses long address lists and hides the empty log panel.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `interface`: primitives, copy rules, table footer, and administration navigation.
- `admin-console`: navigation categories, unbuilt sections, Limits & Security, and node detail.
- `branding`: contrast of the configured colors in each theme.
- `audit-logs`: outcome colors.
- `console`: details strip.
- `servers`: SFTP credentials card layout.

## Impact

- Frontend only: branding, shared primitives, `FormSheet`, `ResourceTable`, administration navigation, and the screens that pass descriptions.
- `docs/agents/interface.md` and `docs/agents/interface-design.md` gain the new rules.
- No API, backend, or data changes.
