# Common scripts

Reusable command snippets for this repository. Agents: **read before inventing**; **append** when the same sequence would otherwise be regenerated.

## How to add an entry

1. Short title (what it does).
2. When to use (one line).
3. Snippet (bash / `uv run` / `vp` as appropriate).

---

### Install JS dependencies

When: clean clone or lockfile change.

```bash
pnpm install --frozen-lockfile
```

### Rust workspace tests

When: before commit, or when editing crates under `crates/`.

```bash
cargo test --workspace --locked
```

### Web UI checks, tests, and build

When: before commit, or when editing `apps/webui/`.

```bash
pnpm exec vp check
pnpm exec vp run -r test
pnpm exec vp run webui#build
```

### Web UI end-to-end tests

When: verifying browser flows in `apps/webui/e2e/`.

```bash
pnpm exec vp run webui#e2e
```

### Local dev server

When: manually testing the Web UI against the Rust server.

```bash
pnpm exec vp run webui#dev   # Web UI dev server
cargo run -p btb-server      # Rust API server on http://127.0.0.1:7860
```

### Shipping check

When: personal **Merge** phase, after landing on the default branch (no PR). Created on the **first** such Merge; later Merges only run the script.

```bash
# Filled in on first Merge, e.g.:
bash agents/scripts/check-shipping.sh
```
