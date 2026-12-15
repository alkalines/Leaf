---
name: git-commits
description: Create, amend, squash, or write messages for git commits. Use whenever the user asks to commit changes, you finish work that should be committed, you are asked to write or fix a commit message, or you are about to run git commit / git amend. Every AI-assisted commit created under this skill must carry a Linux Kernel style Assisted-by trailer identifying the agent and the exact model, and the agent must ask the human for its identity when it does not know it.
---

# Git commits

Commits created or materially assisted by an AI agent must disclose that assistance following the **Linux Kernel AI assistant rules**: a trailer naming the agent tool and the exact model that did the work, e.g. `Assisted-by: Oh-My-Pi:nexus/auto`. The trailer is disclosure, not authorship — the human who commits and reviews the change remains responsible for it, and the trailer never replaces a human `Signed-off-by` where the project uses one.

## The Assisted-by trailer (mandatory)

- Every commit an AI agent authored or materially assisted with MUST end with an `Assisted-by: <Agent>:<model>` trailer in the trailer block.
- `<Agent>` is the name of the agent tool or harness you are running as (not the company behind the model, and not a persona name a client assigned you for presentation).
- `<model>` is the exact model identifier you are running as, verbatim, not a marketing name, a family name, or a guess.
- If several distinct agents or models materially contributed (for example a squash combining their work), add one `Assisted-by:` trailer per distinct agent+model pair. Do not list tools that only ran a command or were mentioned in passing.
- Never invent, infer, or borrow an identity. Branding, a presentation name, or something the user called you is not evidence of your agent or model identity.

### If you do not know your identity, ask

If you do not reliably know your agent name or your exact model identifier, **stop and ask the human before committing** — for example: "I need to add the AI assistance trailer. Which agent name and exact model identifier should I use?" Wait for their answer and use it verbatim. Never fabricate a plausible-looking model name to avoid asking, and never commit without the trailer just because asking is awkward. If the human cannot or will not provide the identity, say so plainly and ask how they want to proceed; do not silently omit the trailer and do not invent one.

This repository's existing commits spell it `Assisted-By: Oh-My-Pi:<model>`; keep the same harness name and the model you actually ran as.

## Message shape

- Subject: one line, imperative mood, Conventional Commits prefix and scope where it fits (`feat(app-servers): …`, `fix(http-sessions): …`, `test(domain-servers): …`, `chore(...)`, `docs(...)`), describing the change itself rather than the process ("add jobs outbox rollback test", not "fix stuff").
- Body: explain *what* changed and *why* it was needed, including constraints or discoveries a reviewer cannot see from the diff (failed alternatives, limits hit, follow-ups deliberately left out). Wrap body lines at about 72 columns — this section is the exception to the unwrapped-prose rule in the documentation skill, because commit bodies are read in terminals and `git log`.
- One logical change per commit. Split unrelated fixes, formatting sweeps and refactors into separate commits; subject and body must describe everything in the commit and nothing outside it.
- Trailers form their own final block separated from the body by a blank line, one trailer per line (`Assisted-by:`, and human `Signed-off-by:`/`Reviewed-by:` only when the human actually performed that role — never sign off on someone else's behalf):

  ```
  feat(app-servers): reject transitions out of deleting

  `Server::mark_running` accepted a `deleting` server, so a late
  provisioning callback could revive a server whose jobs were already
  enqueued for removal. Reject every transition out of `deleting` with
  `DomainError::Conflict` and cover it in the state-machine suite.

  Assisted-by: Oh-My-Pi:nexus/auto
  Signed-off-by: Human Name <human@example.com>
  ```

- When amending or squashing AI-assisted work, preserve or correct the trailers to reflect who actually did the final work: keep an existing accurate `Assisted-by:`, replace an inaccurate one only with the verified identity (ask the human if unsure), and collapse duplicates after a squash.

## Before committing

- Show or confirm the exact commit (subject, body, trailers, and file list) when the user asked you to commit; never commit, push, open a pull request, or publish without explicit authorization.
- Stage only the files that belong to the logical change — no stray formatting, generated files, or in-progress code swept in by `git add -A` without checking `git status` and the diff first. Never stage `target/`, `node_modules/`, `dist/`, `.env`, `data/`, or `*.log`.
- Verify with `git log -1 --format=full` (or `git show --stat`) that the trailer block landed intact and that no `Co-authored-by` or AI-attribution line elsewhere contradicts it.

## Leaf profile

- Branch per OpenSpec change off `main` (`<type>/<change-name>`, e.g. `feat/server-state-machine`); integrate through pull requests targeting `main`; never commit directly to `main`.
- One commit per completed item of `TODO.md` or per task group of the change, so history reads as proposal → implementation → verification and each commit can be reverted independently.
- The `[x]` marking of the completed `TODO.md` item goes in the same commit.
- Commit only after `just verify` is green (or after reporting precisely which checks are blocked and why).
- Never commit focused tests, debugging leftovers, `#[ignore]`d tests, or generated files that a generator normally refreshes (`frontend/src/routeTree.gen.ts`, `frontend/src/client/`, `frontend/openapi.json`, `backend/crates/workspace-hack/`, `Cargo.lock`).
- Commit messages are English-only, like everything else in the repository.
