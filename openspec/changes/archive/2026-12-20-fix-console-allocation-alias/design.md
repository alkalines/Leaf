# Design

## Shared label

An allocation's displayed address already exists on the API view (`address`, which omits the port when `show_port` is false) and its alias is optional. A shared helper formats the pair as `alias (address)` when an alias exists and `address` otherwise. The allocations list already uses that format; the node allocation table duplicates the logic from raw fields, and the Console page ignores the alias.

The helper takes the fields it needs instead of a concrete view type so all three callers share one implementation without coupling to one generated schema.

## Console page

`usePrimaryAddress` selects the primary allocation (or the first bound allocation) and returns the shared label instead of the bare `address`. A server without allocations still shows the em dash placeholder.

## Tradeoffs

- The Console page shows both the alias and the bound address, matching the allocations list; an alias alone would hide the address operators need for troubleshooting.
