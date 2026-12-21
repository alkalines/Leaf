# Design

## Explicit allocation on creation

`CreateServer` gains an optional `allocation_id`. The HTTP handler parses it into an `AllocationId` and passes it through `NewServer` to the create service. The service already holds the node placement lock and already checks node visibility and capacity. When an allocation id is present it reads the allocation, refuses a missing allocation or one owned by another node with `not_found("allocation")`, and refuses a bound allocation with `conflict`. When absent it keeps choosing the lowest free port as before. The existing `bind_allocation` call remains the single write, and its transactional double-bind guard still protects concurrent creates.

Returning `404` for an allocation on another node avoids revealing which node holds an id the caller cannot use.

## Available allocation read

The container dialog is used by regular users, while `GET /nodes/{id}/allocations` requires the administrative `AllocationList` permission. A dedicated read, `GET /api/v1/allocations/available?node_id=`, lives beside the allocation routes in `http-nodes` and is open to any authenticated caller with visibility of the node. It returns only free allocations, ordered by port, as a paged collection with a slim view carrying id, displayed address, port, alias, and port display flag. The displayed address replaces an unspecified bind IP with the node hostname, matching the server allocation view, so the option reads as the address the server will later show. The administrative list is unchanged.

The route is registered before `/allocations/{id}` so the literal segment wins, following the existing `/nodes/placement` precedent.

## Container dialog

The container creation dialog adds an Allocation select after Owner. It offers Automatic (the empty value) and the free allocations returned for the selected node, labelled with the shared `allocationAddressLabel` helper so alias and hidden-port display match the server Network page. Changing the node clears the selected allocation, and a successful creation resets it. Submitting sends `allocation_id` only when an allocation is selected, so Automatic preserves the existing request shape. The virtual machine dialog is untouched.

## Tradeoffs

- The select loads the first 200 available allocations for a node, matching the egg select's `per_page=200`. A node with more free ports than that needs the Automatic option or a later searchable picker.
- The panel does not pre-filter locked allocations; a locked free allocation can still be bound at creation, matching how adding an allocation on the Network page treats locks.
