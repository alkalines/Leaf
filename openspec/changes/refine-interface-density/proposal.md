## Why

A screenshot pass over every screen showed the interface repeating itself: each data table opens with a page title and description, then a card title and description that restate them, then four labeled toolbar buttons (Search, Advanced search, Columns, and the screen's action) that read as one heavy bar on all 41 tables. The administration shell spends a 56px bar on the word "Administration", summary cards box their icons and repeat their label in a hint, and the server Files page lists eight tools as full settings rows. The result is crowded and noisy without adding information.

## What Changes

- Table toolbars show Search, Advanced search, and Columns as icon-only buttons with tooltips and accessible names, and render the screen's actions as their own button group beside them; the first create action of a table renders in the primary style.
- Tables no longer carry descriptions. A table that is the only content under a page header hides its title visually and keeps it as the accessible name.
- The administration shell drops the top bar above the content.
- Summary cards show their icon inline without a tile, and hints appear only when they add information; the administration Notifications card uses the neutral tone.
- The server Files page moves its file tools (search, create directory, copy, pull URL, compress, decompress, signed URL) into a More menu in the files table toolbar and removes the File tools section.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `interface`: shared data table toolbar, table titles and descriptions, table action styles, administration shell chrome, and summary cards.
- `servers`: the Files page offers its file tools from the files table toolbar.

## Impact

- Frontend only: `ResourceTable`, `StatCard`, `AdminShell`, the server Files page, and every screen that passes a table description or a create action.
- `docs/agents/interface-design.md` and the Leaf Oxlint plugin gain the new table rules.
- No API, backend, or data changes.
