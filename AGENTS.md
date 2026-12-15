# Agent guide

English only for agent-facing docs in this repository. Prefer this file, then `CONTRIBUTING.md` / README, over invented process.

This repo was set up as a **personal / push-owned** project. The short continue skill is already installed; agents must not re-judge personal vs foreign at runtime.

## Project overview

biliTickerBuy-rs — a Rust rewrite of the upstream [biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) with a bundled Vue 3 Web UI.

- Monorepo layout: runnable targets under `apps/` (`apps/server` → `btb-server` API + static Web UI; `apps/webui` → Vue 3 SPA), reusable core library under `packages/bili-core` (network, auth, ticket lookup, purchase engine, notify, update), test helper under `packages/bili-testkit`.
- Vue 3 + Nuxt UI v4 + Tailwind CSS v4 frontend under `apps/webui/`, built with vite-plus (`vp`).
- Docs: [`docs/architecture.md`](docs/architecture.md) (system overview, modules, data flow), [`docs/rust-rewrite.md`](docs/rust-rewrite.md), [`docs/installation.md`](docs/installation.md), [`docs/docker-deployment.md`](docs/docker-deployment.md).
- The historical Python implementation is not kept in this working tree; inspect it through the `upstream` remote or Git history when needed.
- Common commands live in [`.agents/common-scripts.md`](.agents/common-scripts.md); update the matching docs when architecture or packaging changes.

## Indexed rules

Read and follow these when relevant (plain Markdown under `.agents/rules/`):

| Rule | Path | When |
| --- | --- | --- |
| Project best practices | [.agents/rules/project-best-practices.md](.agents/rules/project-best-practices.md) | Creating/changing projects |
| Code principles | [.agents/rules/code-principles.md](.agents/rules/code-principles.md) | Writing code |
| Git checkout layout | [.agents/rules/git-checkout-layout.md](.agents/rules/git-checkout-layout.md) | Cloning / parallel tasks |
| No Chrome Dev for debugging | [.agents/rules/no-chrome-dev-for-debugging.md](.agents/rules/no-chrome-dev-for-debugging.md) | Browser automation |
| Frontend design | [.agents/rules/frontend-design.md](.agents/rules/frontend-design.md) | UI / landing design |
| GitHub repos default private | [.agents/rules/github-repos-default-private.md](.agents/rules/github-repos-default-private.md) | Creating GitHub repos |

## Local checkout layout

Follow the indexed rule [.agents/rules/git-checkout-layout.md](.agents/rules/git-checkout-layout.md). Summary: checkouts live under `~/projects/<category>/<repo>.worktrees/` with `main` plus branch-named worktrees and a sibling `<repo>.code-workspace`.

**One task → one worktree.** Do not `git checkout -b` on the busy `main` checkout for a parallel task.

## Temp directory

`temp/` is gitignored. Use it for local drafts (PR/issue text, scratch files). Never `git add` it.

## Continue workflow

Project skill: `.agents/skills/continue/SKILL.md` (personal short variant, chosen at repo setup).

Phases: **Develop and push → Merge**. Creating the feature worktree is part of Develop and push — begin implementation in the same invocation. **No PRs** — Merge squash-merges the feature branch into the default branch with git and pushes. If the repo has frontend, verifies deploy via `scripts/check-shipping.sh` (`pnpm run shipping:check`) (created on first Merge, reused after); then **always** cleans the development branch (remote, local, worktree, workspace). Prefer this file over any global continue skill.

## Common scripts catalog

Before inventing a non-trivial script, read [`.agents/common-scripts.md`](.agents/common-scripts.md).

When you repeatedly need the same command sequence, **append it there** (title + when to use + snippet) and reuse it next time. Goal: stop regenerating the same scripts in chat.

## Tests

Optimize toward a small, meaningful suite:

- Cover behavior that can regress; skip duplicates of the same assertion path.
- When editing tests, remove obsolete or unnecessary cases in the same change when safe.
- Do not add tests that only mirror implementation details with no failure signal.

## Visual design plan (GUI)

If this repo has (or will have) a GUI application — website, Android, iOS, desktop, or similar — maintain [`docs/visual-design-plan.md`](docs/visual-design-plan.md).

- Treat it as the living visible design plan (layout, type, color, motion, key screens).
- After meaningful UI work, update the plan in the same effort so it stays accurate.
- Refine weak or outdated sections when you notice them — the plan should iterate itself through normal agent work.

## Visual inspection after UI bugs

Whenever a **UI bug** is fixed, run a **visual inspection** of the affected UI (browser snapshot, screenshot, and/or device/emulator preview) before marking the fix complete. Do this even if automated tests pass.

## GitHub Actions

Do **not** run workflows on development / feature branches by default. Limit `push` / `pull_request` triggers (or job `if:` gates) to the default branch (`main`) unless the user explicitly asks for broader CI.

## Auto-iterate this guide

Agents may update this file and the linked agent docs when process gaps appear (missing script entries, stale design notes, wrong CI filters). Keep changes concise and English-only. Do not commit unless the user asks. Do not replace the continue skill with the foreign variant unless the user asks to re-run new-repo-setup.
