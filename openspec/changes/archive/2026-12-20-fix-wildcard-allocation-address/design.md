# Design

## Resolved server allocation address

The domain allocation keeps its bind IP and `display_address` unchanged, because the node administration table must keep showing the actual bind IP. The server-facing allocation view resolves the display address: when the allocation IP is unspecified (`0.0.0.0` or `::`), the hostname of the server's node replaces it, with the port appended unless `show_port` is false.

The node hostname is the address operators configure on the node. Using it for wildcard allocations gives users a connectable address without changing what Wings binds to.

## Where it applies

The resolution lives in `http-servers` for the server allocation views returned by list, add, and update, so the Console page and the server Network page both show the connectable address. The allocation alias label in the frontend continues to wrap the resolved address as `alias (address)` when an alias is set.
