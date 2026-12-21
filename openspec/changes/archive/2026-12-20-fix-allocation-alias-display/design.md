# Design

## Label format

`allocationAddressLabel` returns the allocation's resolved `address` when no alias exists. With an alias, the alias replaces the bind host: `alias:port` when the port is displayed and `alias` when port display is disabled. The port comes from the allocation's `port` field, so the label does not depend on the resolved address containing a port.

## Callers

The Console page's primary address, the server Network allocations table, and the node allocation table all call the shared helper, so they agree on the format. The backend continues to return the resolved bind address and the raw bind IP; only the displayed label changes.
