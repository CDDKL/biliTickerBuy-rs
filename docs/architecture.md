# Architecture

## Overview

biliTickerBuy-rs is a Rust rewrite of the upstream
[mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) project. It
buys tickets on Bilibili 会员购 (show.bilibili.com). Version 0.2.0 is released
from this repository as a Rust Cargo workspace under `crates/` plus a Vue 3 Web
UI (`apps/webui`, pnpm workspace driven by vite-plus `vp`) served by a local
Rust HTTP API (`btb-server`, axum, binds `127.0.0.1` by default). The legacy
Python/Gradio implementation remains at the repo root as a behavior reference
and is not part of the Rust release packages. Full commit history and upstream
authorship are preserved; the `upstream` remote is kept fetch-only (`no_push`)
to review and merge upstream features/fixes.

```
Browser (Vue 3 SPA) ──fetch /api/*──▶ btb-server (axum) ──▶ bili-* crates ──▶ Bilibili
        ▲                                   │
        └──── SSE /api/logs/stream ◀────────┘ (BuyEvent ring buffer + broadcast)
```

## Crates

| Crate | Responsibility |
|---|---|
| `bili-core` | Shared error type, 会员购 error-code table and message formatting |
| `bili-http` | Blocking HTTP client (`ureq`) with configurable base URLs (`Endpoints`), cookie header, 429/non-JSON classification; abstract H2 client with one-shot protocol/timeout recovery, local fan-out createV2 client (JA3 TLS 1.3 + `h2` transport), proxy pool rotation/health and 100001 callback |
| `bili-time` | NTP sync (`rsntp`), bili `Date` header check, calibrated clocks (`TimeUtil`) |
| `bili-auth` | QR login, nav user info, multi-account `CookieManager`, TinyDB-format `KvStore` (`cookies.json`/`config.json`) |
| `bili-purchase` | ctoken generation, pre-arm, wait/page gate, prepare → createV2 loop, periodic project re-check scheduler, throttling (`governor` token bucket + backoff), payment info, multi-account planning |
| `bili-notify` | Push channels (Bark, ServerChan, PushPlus, Ntfy, MeoW, Telegram) with sync retry and background resend |
| `bili-update` | GitHub release selection (PEP 440 via `pep440_rs`) and local self-update installation (platform archive selection, `SHA256SUMS.txt` verification, safe `.tar.gz`/`.zip` extraction, whitelisted replacement that preserves user data files, macOS `.app` re-signing) |
| `bili-project` | Project/ticket/buyer/address lookup (`getV2`, `infoByDate`, link-goods guests, new mall `items_detail` normalization), ticket-config generation, buyer-identity preview |
| `btb-server` | axum local API for the Web UI: auth/QR/cookies/accounts, account-scoped project lookup + config generation, persistent task records (`tasks.json`) with per-task account/ticket/buyer/start-time parameters plus the per-task Clash-proxy toggle, task runner (threads, shared limiter, balanced/queue/local_fanout proxy assignment; Clash-enabled accounts stick to distinct listener ports capped by configurable `clashProxyMaxPorts`, default 3), edit/start/stop/delete/export-config endpoints, SSE live logs, notify/proxy settings, proxy connectivity test + provider fetch, update check against `CDDKL/biliTickerBuy-rs` releases, local self-update apply (`POST /api/update/apply`: refuses while tasks run, downloads/verifies/extracts the matching platform package, replaces only packaged files in the install dir, keeps data files untouched, spawns the updated binary with `--restart` and exits after the response so the new server re-binds the same port), time sync; serves `apps/webui/dist`, or the bundled `web/` directory next to the binary when `BTB_WEB_DIST` is unset |
| `bili-config` | Ticket config JSON model (generation from selection pending) |
| `bili-proxy` | Proxy list parsing/rotation, provider API detection/fetch/parsing, connectivity testing with exit IP, cooldown/backoff state, per-task proxy list builders; built-in Clash/Mihomo discovery (config parsing with a configurable listener cap, isolated auxiliary core with one loopback HTTP listener per node, Bilibili health probe and unique exit-IP pool) |
| `bili-testkit` | Dev-only blocking adapter over `wiremock` for loopback e2e tests; `btb-mock-bilibili` binary (scripted fake Bilibili) for browser e2e |
| `btb-cli` | `btb` binary (currently `errcode`, `--version`) |

## JS packages (pnpm workspace)

| Package | Responsibility |
|---|---|
| `apps/webui` | Vue 3 + TypeScript SPA. Tabs: 抢票任务 (no current-account display or account switching; the “已登录 X 个账号” control and contact-phone field sit side by side at the top as sibling form fields with matching layout, the account control opens the account-list dialog; time source and refresh-list buttons sit in a toolbar directly above the task list; “添加任务” entry sits in the task list — centered in the empty state or as a trailing add tile in the grid; “添加账号” dialog with a compact logged-in account list (`name(uid)`), QR code + cookie import and auth-state polling while open, all dialogs using UModal’s built-in top-right close button + “添加任务” modal with account selection, project query, ticket/buyers/address, start time and buy parameters plus a per-task “use Clash node egress” toggle shown in add/edit with a port-cap hint and non-blocking shared-account/proxy-exit warning alerts + task cards with top-level non-blocking shared-account/proxy-exit warning alerts, activity name (truncated) / ticket tier / buyer / account / request interval info, on-card edit and start/stop buttons, an export/delete menu + click-card live log dialog + localStorage history dropdowns for contact phone, project link, buyer name/phone with default last-used fill and per-entry delete), 日志 (SSE live log, filter/search/follow), 代理设置 (proxy list save/clear/test, provider API save/fetch, assignment strategy + policy settings including `clashProxyMaxPorts`, plus advisory warnings for direct exits, balanced overlaps and fan-out pool sharing), 推送设置, 检查更新 (check channel, release notes/assets, one-click local update with progress and restart/reload polling), 常见问题. Each tab has its own `vue-router` route (`/tasks`, `/log`, `/proxy`, `/settings`, `/update`, `/problems`); `/` and unknown paths redirect to `/tasks`, and tab components stay cached with `KeepAlive` so switching tabs preserves local state while inactive DOM (including the push-settings password fields) stays detached from the document. First visit follows `prefers-color-scheme`; the header toggle then switches explicitly between dark and light (`@vueuse/core` `useColorMode`, persisted in `btb-theme`) with no separate system-follow option. |

Dependency direction: `btb-server` → (`bili-project`, `bili-purchase`, `bili-auth`, `bili-notify`, `bili-proxy`, `bili-update`, `bili-time`); `btb-cli` → `bili-purchase` → (`bili-auth`, `bili-time`, `bili-http`, `bili-core`); `bili-http` → `bili-proxy`; `bili-notify`/`bili-update` → `bili-http`. Nothing depends on `btb-cli`.

## Buy data flow

1. Config JSON (from the 配置 tab / later the web UI) → `Buyer::new` extracts cookies, stringifies `buyer_info`/`deliver_info`.
2. **Pre-arm** (before sale time): nav login check → project `getV2` (hot-project flag) → connection warm-up → NTP sync; each stage emits a `timing` event.
3. **Wait** on the NTP-corrected clock (`TimeUtilClock`), optional page gate (mobile page HTML / `items_detail/info canClick`); logs fire lateness.
4. **Prepare** (`/api/ticket/order/prepare`) with a prepare ctoken → token/ptoken.
5. **createV2** batches (fresh ctoken per batch) until success / terminal code / token expiry (re-prepare) / retry limit.
6. Every prepare/create request passes the shared `SharedLimiter`; throttling responses back off exponentially with jitter and `Retry-After`.
7. Every N create attempts (random between `refreshIntervalMinCount` and `refreshIntervalMaxCount`) and after errno 100001 the buyer re-checks hot/warm project details; proxy selection/assignment comes from persisting settings (`proxyAssignmentStrategy`: balanced / queue / local_fanout) when tasks are started by `btb-server`.
8. Success → `getPayParam` → `PaymentResult` (falls back to order detail URL) → notifications.

Events (`BuyEvent`, serde-serialisable) are pushed to a callback; `btb-server` stamps them with
`seq`/`task_id`/`ts`, keeps the last 5000 in a ring buffer and broadcasts them. `GET /api/logs/stream`
(SSE) replays the backlog after `?after=` / `Last-Event-ID`, then streams live, so reconnects
don't lose or duplicate lines (the UI also drops `seq` ≤ last seen).

Task flow: the add/edit modal asks `GET /api/project?input=&uid=` so lookup uses the selected
account's cookies and stores the context per `(uid, project_id)`. Confirming calls
`POST /api/tasks` with the account uid, project, ticket/buyer/address selection, run
parameters and the `use_clash_proxy` flag; the server builds the config with that account's
cookies, saves it under `<data_dir>/configs/`, appends a persisted task record in
`<data_dir>/tasks.json`, and starts the task immediately (an optional start time makes the
runner wait on the calibrated clock). When `use_clash_proxy` is enabled, the server reads the
local Clash/Mihomo profile (`BTB_CLASH_CONFIG` or platform defaults), launches an isolated
auxiliary Mihomo core under `<data_dir>/clash-aux/` (`BTB_CLASH_BIN` or auto-detected binary)
exposing one loopback HTTP listener per node, probes listeners against Bilibili, deduplicates
nodes by public exit IP. Listener creation is capped by the `clashProxyMaxPorts` setting
(default 3, clamped `1..=64`) so the auxiliary core never consumes more upstream node slots
than configured. Assignment is deterministic and account-sticky: all Clash-enabled tasks for one
account share that account's listener port; a new account picks the least-used healthy port
(fewest running/queued tasks first, then fewest distinct accounts, fewer total tasks, then pool
index). When accounts exceed the cap, the least-used ports are reused deterministically instead
of creating extra listeners. Saved tasks are normalized to the active pool on pick/start, task
creation/edit/start writes the chosen URL to `clash_proxy_url` in `tasks.json` (10-minute health
cache), and a restarted task keeps its account's stored URL when it is still in the active pool.
Disabling the toggle clears the URL. Disabled tasks keep using the global proxy
pool/direct settings. The Web UI adds non-blocking Chinese warnings: in 代理设置 for direct
exits, balanced-assignment overlap and fan-out pool sharing; in 抢票任务 and the add/edit modal
when different tasks reuse one account (same-account rate-limit warning even with distinct IPs)
or when simultaneously started tasks may share one proxy exit (Clash port collisions/cap
overflow, balanced round-robin collisions, fan-out pool sharing, or local direct connection).
`PUT /api/tasks/{id}` regenerates a stopped task's config and resets it to 待开始,
`POST /api/tasks/{id}/start` restarts it, `DELETE /api/tasks/{id}` stops and removes the task and
its config, and `GET /api/tasks/{id}/config` returns the full config (including cookies) only for
the explicit browser export action. Normal task/config responses never include cookies. The legacy
`POST /api/configs` + config-name batch start path still exists and also creates task cards.

## Key tech choices

- `ureq` (blocking) keeps the buy loop simple and deterministic; H2 abstraction, recovery and local fan-out createV2 pool are implemented natively (`h2`) over a custom JA3/JA4-camouflaged TLS 1.3 transport (`crates/bili-http/src/ja3.rs`, `ring` + `h2`). The default `Ja3H2Client` uses this transport for HTTPS requests to show.bilibili.com and falls back to `ureq` for other hosts/non-HTTPS.
- `governor` for rate limiting, `rsntp` for NTP, `pep440_rs` for versions, `wiremock` for tests — official/well-maintained crates instead of bespoke code. Custom code: ctoken (Bilibili-specific), backoff policy (a few lines), wiremock blocking adapter (sequenced responses + request recording for sync tests).
- Web: `axum` + `tower-http` (`ServeDir`) + `tokio-stream` for SSE (SSE over WebSocket: one-way log stream, auto-reconnect with `Last-Event-ID` built into `EventSource`). Blocking crates run in `spawn_blocking` / one thread per buy task.
- Frontend: official Vue tooling (`@vitejs/plugin-vue`, `vue-tsc`, `@vue/tsconfig`, `@vue/test-utils`), Nuxt UI v4 (`@nuxt/ui` components + Tailwind CSS v4), `vue-router` for per-tab history-mode routes, `@vueuse/core` for theme/interval, `qrcode` for login/payment QR. Theme follows the OS preference on first visit, then toggles between dark and light.
- Tests: Vitest via `vp test` (happy-dom), Playwright on stable Google Chrome (`channel: "chrome"`, no browser download) against the real `btb-server` + `btb-mock-bilibili`; a context route aborts any non-127.0.0.1 request.
- No compatibility shims: invalid KV files are errors, no legacy-format migration.

## Release, packaging and CI/CD

- Version: Cargo workspace version and `btb-server /api/health` / `btb --version`
  are `0.2.0`; the first independent release tag is `v0.1.0`.
- Release artifacts (`v*.*.*` tags): `biliTickerBuy-<tag>-<platform>.tar.gz|zip`
  for `linux-x86_64`, `linux-aarch64`, `macos-aarch64`, `macos-x86_64`,
  `windows-x86_64`. Each package contains `btb-server`, `btb`, built `web/`
  assets, `start.sh` / `start.bat`, `README.md` and `LICENSE`. Linux/macOS run
  from source builds use the same layout; `btb-server` finds `web/` beside the
  executable automatically.
- `.github/workflows/ci.yml` runs `cargo test --workspace --locked`, Web UI
  type/lint checks, unit tests and the production Vite build on pushes/PRs.
- `.github/workflows/release.yml` builds the Web UI once, builds native Rust
  binaries on each platform runner, stages/archives packages, writes
  `SHA256SUMS.txt` and publishes them to the GitHub Release for the tag via
  `gh release create`/`upload`.
- `.github/workflows/container-image.yml` builds the multi-stage Rust + Web UI
  `Dockerfile` for `linux/amd64` and pushes `ghcr.io/cddkl/bilitickerbuy-rs`.
- `install.sh` downloads the matching release tarball from
  `CDDKL/biliTickerBuy-rs`, installs it under `~/.local/share/biliTickerBuy`
  and creates the `btb` launcher. `docs/installation.md` and
  `docs/docker-deployment.md` describe binary, script and Docker usage.
- Upstream sync: `git fetch upstream --tags --prune`, inspect changes with
  `git log --oneline main..upstream/main`, then `git merge upstream/main`.

## Run / build / test

```bash
cargo build --workspace
cargo test --workspace          # all network tests hit 127.0.0.1 only
cargo run -p btb-cli -- errcode 100009
uv run scripts/test_mapping.py  # regenerate the Python→Rust test table
```

Web UI:

```bash
vp install                              # pnpm workspace install
cargo run -p btb-server                 # API on http://127.0.0.1:7860
vp run webui#dev                        # Vite dev server, proxies /api → 7860
vp run webui#build                      # → apps/webui/dist
BTB_WEB_DIST=apps/webui/dist cargo run -p btb-server   # serve the built UI + API
vp run webui#test                       # Vitest unit/component tests
vp run webui#e2e                        # build + Playwright (Chrome) vs btb-server + mock Bilibili
vp check                                # oxfmt + oxlint (type-aware) for the JS workspace
```

`btb-server` env: `BTB_BIND` (default `127.0.0.1:7860`), `BTB_DATA_DIR` (cookies.json, config.json,
tasks.json, configs/), `BTB_WEB_DIST`, `BTB_NOTIFY_BASE`, `BTB_RELEASES_URL`, `BTB_NTP_SERVERS` (`none` disables).

Point the client at another server (e.g. a local mock) with
`BTB_SHOW_BASE`, `BTB_PASSPORT_BASE`, `BTB_API_BASE`, `BTB_MALL_BASE`.

## Deploy

Release packages contain `btb-server`, `btb`, `web/` and launch scripts; `btb-server` resolves
`BTB_WEB_DIST` first, then `web/` next to the executable, then `apps/webui/dist` in the working
directory. `BTB_BIND` controls the listen address and `BTB_DATA_DIR` controls where runtime data is
stored. Docker builds the same binaries + Web UI in a multi-stage `Dockerfile`
(`BTB_BIND=0.0.0.0:7860`, `BTB_WEB_DIST=/app/web`, `BTB_DATA_DIR=/data`, volume `/data`).
