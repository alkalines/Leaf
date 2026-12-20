# Design

## Server Network page

The server allocation table gains an Edit alias row action for callers with allocation update access. The action opens the shared form sheet with the allocation's current alias, and saving sends a PATCH with the trimmed alias to the existing update endpoint before invalidating the allocations query.

## Backend normalization

The update handler treats a blank alias as a clear, so the form can remove an alias by submitting an empty value. The alias is trimmed before storing. A null or omitted alias stays unchanged, matching the existing partial update behavior for the other fields.

## Tradeoffs

- The node allocation table still only removes allocations; editing an alias happens from the server that owns the allocation, where the update endpoint already enforces server permissions.
