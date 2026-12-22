## Context

The user reviewed seven findings from a screenshot and code pass and approved all of them, including two that `refine-interface-density` had left out (the Console strip and hiding pagination) and brand color handling, which that change declared out of scope.

This change is stacked on `refine-interface-density`, which is still active because its `just verify` task is blocked. Both modify "Shared data table behavior" and "Administration shell navigation"; the deltas here start from that change's text, so `refine-interface-density` must be archived first.

## Goals / Non-Goals

**Goals:**
- Make primary controls and status labels readable in both themes for any brand color.
- Remove text, controls, and navigation entries that tell the user nothing.
- Make the rules hold without review effort.

**Non-Goals:**
- Changing the saved brand color or its default.
- Building the hidden sections or deleting their reserved routes.
- Confirmation dialog copy, which states consequences.
- Placeholder cards inside built pages (API keys, Notifications, SMTP), which their own specs require.

## Decisions

### Readable brand colors are computed per theme and selected in CSS
`applyBranding` writes one readable value per theme (`--brand-primary-light`, `--brand-primary-dark`, and the same for accent and the foregrounds), and `index.css` maps `--primary` to the matching variable in `:root` and `.dark`. Switching themes needs no JavaScript. The previous inline `--primary` on the root element overrode both palettes. The shade keeps the hue and saturation and moves HSL lightness until the contrast reaches 3:1, the WCAG minimum for controls. Mixing with white was rejected because it turns navy into gray.

### Descriptions leave the component types
`PageHeader`, `AdminPageHeader`, `SettingsGroup`, and `AdminPlaceholder` lose `description`, so a new one fails the type check. This is stronger than a lint rule and has no escape comment. `FormSheet` replaces it with `target`, the record or selection the form acts on, because that is data a user needs before submitting. `SettingsRow` keeps `description`: whether a row needs one is a judgment the design contract describes.

### Pagination footer follows the row total
`ResourceTable` hides the footer when a finished request reports zero rows. While loading it stays, so a populated table does not shift.

### Unbuilt sections leave the navigation data
The ten entries are deleted from the section list instead of being flagged as hidden. Each owning change (`add-node-monitoring`, `add-node-firewall`, `add-server-notifications`, `add-api-access`) adds its entry back when the screen works. Routes and their inert pages stay, so those changes replace a page rather than create one.

## Risks / Trade-offs

- A brand color can render differently from the configured hex in one theme. The saved value and the picker are unchanged, and colors that already pass are untouched.
- Active changes that assume a navigation entry exists must add it. The entries are one object each.
- Hiding the footer removes the page-size control from empty tables, where it had no effect.
