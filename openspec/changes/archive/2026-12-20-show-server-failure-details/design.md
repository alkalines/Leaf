# Design

## Context

`ServerService::create` (`app-servers/src/service.rs`) checks node status, capacity via `Node::viable_for`, and free allocations, returning `DomainError::Conflict` with a fixed string on each refusal. Provisioning then runs in the worker (`provisioning.rs`), which calls `mark_failed(reason)`; `error_reason` is stored, exposed on `ServerView`, but rendered by no screen. The servers spec ("A server needs a live node", "Server list and creation") and the interface spec ("Server-scoped navigation") are the owning requirements.

## Goals / Non-Goals

**Goals:**

- Make every refusal on the create path name the node and the blocking resource, with amounts, so the user can change the request.
- Render the recorded `error_reason` in the two places a user meets a failed server: the kind list's status column and the server-scoped sidebar.

**Non-Goals:**

- Changing the state machine, audit events, or the problem+json shape.
- Re-designing `select_node`'s auto-placement messages (it has no single node to name).
- Showing reasons for other actors (nodes, backups) beyond what `error_reason` already carries.

## Decisions

- **Domain owns the shortage facts, service writes the message.** `domain-nodes` gains `Node::capacity_shortages(...) -> Vec<CapacityShortage>` where `CapacityShortage` is a small enum (cores, memory, disk) carrying requested and available amounts. The service formats them into one conflict detail. This keeps the `fits` overallocation rule in one crate and lets tests assert on facts, not strings.
- **One message per refusal, still `DomainError::Conflict` → 409.** No new error variant, so no HTTP mapping change.
- **Reason rendering is plain destructive status text, not a new component.** The sidebar uses `ErrorText` (it is a page-level failure notice); the table cell uses a muted destructive line so a grid stays compact. Semantic color stays on status text, per the design contract.
- **No field-level error wiring in the dialog.** Validation problems already include the field in the detail (`"{field}: {reason}"`), and `errors` on the problem document remains available for a later pass.

## Risks / Trade-offs

- Message wording changes may touch existing tests that assert the old strings; those assertions are updated, not loosened.
- `error_reason` carries provider error text (Incus messages can be long); the UI truncates visually via existing table/overflow styles rather than mutating the string.
