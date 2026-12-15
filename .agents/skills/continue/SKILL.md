---
name: continue
description: >-
  Advance exactly one phase on this personal repository: Develop and push /
  Merge (no PR; deploy check when frontend, then always clean the development
  branch). Use when the user says /continue, 继续, ship, or asks to progress
  work.
disable-model-invocation: true
---

# Continue (personal — short)

One invocation → **one phase**, then stop. Prefer this project skill over any global continue skill.

This file was installed for a **personal / push-owned** repo at setup time. Do not re-detect ownership or switch to a foreign flow.

**No pull requests.** Land work by merging the feature branch into the default branch with git, then push.

Phases: **Develop and push → Merge** (Merge verifies deploy when frontend, then always cleans the development branch).

## Locate repo

```bash
ROOT=$(git rev-parse --show-toplevel 2>/dev/null) && echo "$ROOT"
git -C "$ROOT" branch --show-current
DEFAULT_BRANCH=$(git -C "$ROOT" symbolic-ref --short refs/remotes/origin/HEAD 2>/dev/null | sed 's#^origin/##' || echo main)
MAIN_ROOT=$(git worktree list --porcelain | sed -n '1s/^worktree //p')
```

Prefer editing project agent files under `$MAIN_ROOT` (the `main` worktree). Read `AGENTS.md` first. Conflict → `AGENTS.md` wins.

## Phase detection

| Condition | Phase |
| --- | --- |
| On default branch, no active feature context **or** feature branch with work not yet committed and pushed | **Develop and push** |
| Feature branch committed+pushed (or commits ready on the feature branch) and ready to land on default | **Merge** |

No Start / PR / OpenPR / Finalize / Wait phases. Creating the branch is part of **Develop and push** — do not stop after the worktree exists; begin implementation in the same invocation.

### Response template

```markdown
- Phase: `<Develop and push | Merge>`
- Done this step: `<…>`
```

## Develop and push

In this single phase:

1. **If still on the default branch** (no feature worktree yet): resolve the requirement (issue `#n` or user text); create a new worktree under `~/projects/<category>/<repo>.worktrees/<branch-name>` (path = branch name); register the folder in `<repo>.code-workspace`. Do not `checkout -b` on the busy `main` checkout. Then **continue immediately** with step 2 in the same invocation — do not stop after branch creation.
2. Implement toward acceptance (from the feature worktree). Verify via repo docs / `package.json`. After a UI bug fix, visual-inspect per `AGENTS.md`.
3. When the slice is ready to land: commit (Conventional Commits; one logical change per commit; never stage `temp/`), then push the **feature branch** with upstream (`git push -u origin HEAD`). Do **not** open a PR.

If still implementing and not ready to push, stop after the work done this turn. Next continue stays on **Develop and push**.

When the feature branch is pushed, stop. Next continue → **Merge**.

## Merge

Order is fixed: **merge into default branch (no PR) → shipping check (if frontend) → clean development branch every time**.

### 1. Land on the default branch

Run from `$MAIN_ROOT` (the default-branch worktree):

```bash
BRANCH="<feature-branch-name>"
git -C "$MAIN_ROOT" fetch origin --prune
git -C "$MAIN_ROOT" checkout "$DEFAULT_BRANCH"
git -C "$MAIN_ROOT" pull --ff-only origin "$DEFAULT_BRANCH"
git -C "$MAIN_ROOT" merge --squash "$BRANCH"
git -C "$MAIN_ROOT" commit -m "$(cat <<'EOF'
<conventional commit summarizing the landed work>

EOF
)"
git -C "$MAIN_ROOT" push origin "$DEFAULT_BRANCH"
```

If squash-merge is empty or conflicts, resolve or stop and report — do not force-push.

Note the new default-branch HEAD for the deploy check.

### 2. Shipping check (frontend only)

Skip this subsection when the repo has **no** frontend/UI surface.

**Has frontend** if any of: `docs/visual-design-plan.md` exists, a web app package (`apps/web`, Nuxt/Next/Vite app), or `AGENTS.md` says so.

#### First Merge that needs a check (script missing)

If `agents/scripts/check-shipping` does not exist (no `.sh` / `.py` / `.mjs` with that stem):

1. Discover how this repo deploys (Vercel, Cloudflare Workers/Pages, GitHub Pages, etc.) from existing config and recent successful production URLs.
2. Create **`agents/scripts/check-shipping.sh`** (or `.py` run with `uv run`) that exits `0` only when the production (or default-branch) deploy for the just-pushed commit is healthy — e.g. deployment status API + HTTP smoke of the live URL. Prefer project tools already in use; keep the script repo-specific and short.
3. Document it in `.agents/common-scripts.md` under **Shipping check**.
4. **Update this continue skill in place** (`.agents/skills/continue/SKILL.md` on the default branch): replace the “First Merge…” instructions with a short “Subsequent Merges” pointer that only runs the script path you created. Prefer committing that skill + script on the default branch in the same Merge when practical.

#### Subsequent Merges (after the script exists)

```bash
# Path filled in on first Merge; example:
bash "$MAIN_ROOT/agents/scripts/check-shipping.sh"
```

Do **not** clean the development branch until the shipping check exits `0`. If it fails, report the failure and stop; leave local cleanup for a retry after deploy is fixed.

### 3. Clean the development branch (every successful Merge)

Always run after a successful land-on-default, and after a successful shipping check when frontend applies:

```bash
FEATURE_ROOT="$ROOT"   # feature worktree, if Merge was invoked there
BRANCH="<feature-branch-name>"
git -C "$MAIN_ROOT" worktree remove "$FEATURE_ROOT" 2>/dev/null || true
git -C "$MAIN_ROOT" branch -d "$BRANCH" 2>/dev/null || true
git -C "$MAIN_ROOT" push origin --delete "$BRANCH" 2>/dev/null || true
```

Drop the folder entry from `<repo>.code-workspace`.

Stop. Development branch is gone locally and on the remote.

## Constraints

- No pull requests for this personal workflow.
- No force-push to the default branch.
- Feature branches need not run GitHub Actions for this workflow.
- Never skip branch cleanup after a successful Merge (and successful shipping check when required).
