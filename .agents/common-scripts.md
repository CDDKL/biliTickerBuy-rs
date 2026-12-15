# Common scripts

Reusable command snippets for this repository. Agents: **read before inventing**; **append** when the same sequence would otherwise be regenerated.

All development commands are exposed from the root `package.json` scripts; run `pnpm run` (or inspect `package.json` for the current list). Repository shell helpers live in `scripts/`.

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

When: before commit, or when editing Rust crates under `apps/` or `packages/`.

```bash
pnpm run test:rust
```

### Web UI checks, tests, and build

When: before commit, or when editing `apps/webui/`.

```bash
pnpm run check
pnpm run test
pnpm run build
```

### Full local verification

When: before pushing a broad change.

```bash
pnpm run ready
```

### Web UI end-to-end tests

When: verifying browser flows in `apps/webui/e2e/`.

```bash
pnpm run e2e
```

### Local dev server

When: manually testing the Web UI against the Rust server.

```bash
pnpm run dev          # Web UI dev server
pnpm run dev:server   # Rust API server (starts at 127.0.0.1:7860, increments when busy)
```

### Package macOS .app

When: building a double-clickable `biliTickerBuy.app` from the current checkout.

```bash
pnpm run package:macos:build
```

Defaults to `/Applications/biliTickerBuy.app` when writable, otherwise `~/Applications/biliTickerBuy.app`; pass `-- --dest <path>` to `pnpm run package:macos` to override.

### Shipping check

When: personal **Merge** phase, after landing on the default branch (no PR). Waits for the `CI` and `Container Image` workflows on the pushed commit to succeed and confirms the `ghcr.io/cddkl/bilitickerbuy-rs:latest` manifest is reachable.

```bash
pnpm run shipping:check
```
