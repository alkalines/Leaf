# Design

## Context

`docs/agents/testing.md` fixes the E2E strategy: everything from scratch, wait for health, run, tear down even on failure. The flow to prove is the one `docs/agents/testing.md` lists: register → login → me → node up → server created → running → stats and console streams → power actions → delete.

## Goals / Non-Goals

**Goals:**
- One command (`just e2e`, API part) that fails non-zero if any step fails and always cleans up.
- The suite pins the whole user-visible flow through real HTTP and real WebSockets against the mock agent.

**Non-Goals:**
- Browser tests (Phase 9 brings Playwright into the same recipe).
- New behavior: where the E2E finds a bug, the fix lands in the owning change/capability, not here.

## Decisions

- **Orchestration in the `justfile` recipe**, not a framework: plain process startup with pids, health polling, and a trap-style teardown, so the harness is readable and has no dependency of its own.
- **The mock agent as the node**: the E2E proves the panel stack, not the providers; real providers get their own verification in `build-real-providers`.
- **`reqwest` + `tokio-tungstenite`** as the only client dependencies, URL from `E2E_API_URL`.

## Risks / Trade-offs

- [Flaky on slow machines] → each wait has a generous timeout with a clear failure message naming the step that never became healthy.
