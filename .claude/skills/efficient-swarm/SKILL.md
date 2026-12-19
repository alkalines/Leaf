---
name: efficient-swarm
description: Clear a large task tree through parallel subagent waves in isolated worktrees, joining finished slices between waves.
disable-model-invocation: true
---

# Efficient swarm

Run this when one agent must clear a task tree (for example an OpenSpec change's `tasks.md`) faster than sequentially. The orchestrator owns planning, integration, and the join checks. Each worker owns one slice in its own worktree.

## Leading words

- **slice**: one topic from the tree that compiles and tests on its own, owned by one worker.
- **wave**: the slices launched together from the same HEAD.
- **join**: applying a finished worker's commit to the feature branch, running the scoped checks, and committing it with its task checkbox.

## 1. Map the tree into slices

Read the task tree and the specs behind it. Group tasks into slices, one worker per slice.

- A slice names its prerequisites: the slices whose merged code it builds on (an importer builds on the egg model, a screen builds on its HTTP routes).
- Independent slices go into the same wave. A dependent slice waits for its prerequisite's join and starts from the new HEAD.
- Keep the orchestrator's `todo` list current, and ask each worker to keep its own.

Completion: every open task belongs to one slice, and every slice lists its prerequisites or "none".

## 2. Launch a wave

Spawn every ready slice in one `task` batch, each with `isolated: true`, an explicit model and effort, and a short `Nexus<Topic>` name (short lowercase names avoid Windows path errors). The worker does not see the conversation, so its prompt carries:

- **Target.** Branch, HEAD, spec files, tasks, and the files the slice owns.
- **Change.** What to build and the API shapes already fixed.
- **Constraints.** Repo rules (English-only, TDD, layering, no edits outside the slice), scoped checks only (affected crates' tests, fmt, clippy), no full-workspace builds or test suites mid-flight.
- **Done.** Task checkbox checked in the same commit, one commit in the worker's worktree, a report of shared files touched and commands run.

When a worker asks a design or blocker question, decide and reply with the concrete shape and the spec constraint behind it. When it reports a bug on the base branch, fix it on the feature branch, commit, and tell the worker to include the same fix so its checks pass.

Cap the wave at what the machine can build at once. Concurrent Rust builds share one CPU and disk, and a wide wave slows every worker.

Completion: every ready slice has a running worker in its own worktree.

## 3. Join a finished slice

1. Apply the worker's patch onto the feature branch and resolve conflicts in shared files: workspace manifest, crate `lib.rs`, composition roots, router, permissions catalog, migration numbering, OpenAPI, `tasks.md`.
2. Run the checks scoped to the affected crates and fix cross-crate breaks the worker could not see (a new trait method every adapter must implement, a test asserting changed output).
3. Check the slice's `tasks.md` box in the same commit, then commit and push.
4. Release the worker (`proc://<name>/kill`) and remove its worktree. Use `ovnfs rm --force` when the patch was applied instead of cherry-picked, because the worktree commit is not in the branch history.

When a worker's branch is many commits behind and its patch conflicts across shared files, drop the worktree and relaunch a fresh worker for that slice on the current HEAD. A fresh run costs less than a stale merge.

Completion: the slice's commit is on the feature branch, its scoped checks pass, and the worker and worktree are gone.

## 4. Open the next wave

After a join, spawn the slices that just became ready, from the new HEAD. Release finished workers promptly so idle processes do not pile up.

Completion: the ready set is running and no finished worker is alive.

## 5. Close

When the tree is empty, run the project's full verification once on the feature branch (`just verify`) and fix what it reports. Sync the delta specs, archive the change, commit and push. Remove leftover worktrees.
