# Design

## Context

`docs/agents/base.md` Phase 11 defines done: following only the README on a clean machine, `just verify` goes green. The material exists in `docs/agents/` runbooks; the README links instead of copying, per the documentation skill.

## Goals / Non-Goals

**Goals:**
- A newcomer goes from clone to `just verify` green using only the README.
- The Incus + Docker firewall fix and its manual connectivity test are recorded where a user will find them.

**Non-Goals:**
- Duplicating runbook content; the README links to `docs/agents/` pages.

## Decisions

- **Link, don't copy**: each setup step links to the owning runbook (`environment.md` for the node, `architecture.md` for the crate map) so there is one home per fact.
- **The firewall fix in the README** rather than `node.md` because a user hits it on a plain Docker+Incus host, not only in the Wings setup.

## Risks / Trade-offs

- [README drifts from the runbooks] → every fact is linked, so drift means a broken link, which review catches.
