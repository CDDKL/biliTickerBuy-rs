# Architecture

## Overview

biliTickerBuy buys tickets on Bilibili 会员购 (show.bilibili.com). The repo is
being rewritten from Python (Gradio UI, kept in place at the repo root as the
reference/working version) to a Rust Cargo workspace under `crates/`, plus a
Vue 3 web UI (`apps/webui`, pnpm workspace driven by vite-plus `vp`) served by a
local Rust HTTP API (`btb-server`, axum, binds `127.0.0.1` by default) that
replaces the Gradio tabs.

```
Browser (Vue 3 SPA) ──fetch /api/*──▶ btb-server (axum) ──▶ bili-* crates ──▶ Bilibili
        ▲                                   │
        └──── SSE /api/logs/stream ◀────────┘ (BuyEvent ring buffer + broadcast)
```

## Crates

| Crate | Responsibility |
|---|---|
| `bili-core` | Shared error type, 会员购 error-code table and message formatting |
| `bili-http` | Blocking HTTP client (`ureq`) with configurable base URLs (`Endpoints`), cookie header, 429/non-JSON classification |
| `bili-time` | NTP sync (`rsntp`), bili `Date` header check, calibrated clocks (`TimeUtil`) |
| `bili-auth` | QR login, nav user info, multi-account `CookieManager`, TinyDB-format `KvStore` (`cookies.json`/`config.json`) |
| `bili-purchase` | ctoken generation, pre-arm, wait/page gate, prepare → createV2 loop, throttling (`governor` token bucket + backoff), payment info, multi-account planning |
| `bili-notify` | Push channels (Bark, ServerChan, PushPlus, Ntfy, MeoW, Telegram) with sync retry and background resend |
| `bili-update` | GitHub release selection (PEP 440 via `pep440_rs`) |
| `bili-project` | Project/ticket/buyer/address lookup (`getV2`, `infoByDate`, link-goods guests), ticket-config generation, buyer-identity preview |
| `btb-server` | axum local API for the Web UI: auth/QR/cookies/accounts, project + config generation, task runner (threads, shared limiter), SSE live logs, notify settings/test, update check, time sync; serves `apps/webui/dist` |
| `bili-config` | Ticket config JSON model (generation from selection pending) |
| `bili-proxy` | Proxy list parsing/rotation (provider APIs pending) |
| `bili-testkit` | Dev-only blocking adapter over `wiremock` for loopback e2e tests; `btb-mock-bilibili` binary (scripted fake Bilibili) for browser e2e |
| `btb-cli` | `btb` binary (currently `errcode`, `--version`) |

## JS packages (pnpm workspace)

| Package | Responsibility |
|---|---|
| `apps/webui` | Vue 3 + TypeScript SPA. Tabs: 生成配置 (login/QR/cookie import/accounts/phone + project → ticket/buyers/address → config), 操作抢票 (config pick, start time/interval/retry, pre-arm, notify, task table, stop, payment QR), 日志 (SSE live log, filter/search/follow), 推送设置, 检查更新, 常见问题. Dark theme first; light theme via toggle (`auto`/`dark`/`light`, `@vueuse/core` `useColorMode`, honours `prefers-color-scheme`). |

Dependency direction: `btb-server` → (`bili-project`, `bili-purchase`, `bili-auth`, `bili-notify`, `bili-update`, `bili-time`); `btb-cli` → `bili-purchase` → (`bili-auth`, `bili-time`, `bili-http`, `bili-core`); `bili-notify`/`bili-update` → `bili-http`. Nothing depends on `btb-cli`.

## Buy data flow

1. Config JSON (from the 配置 tab / later the web UI) → `Buyer::new` extracts cookies, stringifies `buyer_info`/`deliver_info`.
2. **Pre-arm** (before sale time): nav login check → project `getV2` (hot-project flag) → connection warm-up → NTP sync; each stage emits a `timing` event.
3. **Wait** on the NTP-corrected clock (`TimeUtilClock`), optional page gate (mobile page HTML / `items_detail/info canClick`); logs fire lateness.
4. **Prepare** (`/api/ticket/order/prepare`) with a prepare ctoken → token/ptoken.
5. **createV2** batches (fresh ctoken per batch) until success / terminal code / token expiry (re-prepare) / retry limit.
6. Every prepare/create request passes the shared `SharedLimiter`; throttling responses back off exponentially with jitter and `Retry-After`.
7. Success → `getPayParam` → `PaymentResult` (falls back to order detail URL) → notifications.

Events (`BuyEvent`, serde-serialisable) are pushed to a callback; `btb-server` stamps them with
`seq`/`task_id`/`ts`, keeps the last 5000 in a ring buffer and broadcasts them. `GET /api/logs/stream`
(SSE) replays the backlog after `?after=` / `Last-Event-ID`, then streams live, so reconnects
don't lose or duplicate lines (the UI also drops `seq` ≤ last seen).

Config generation: the UI asks `GET /api/project?input=` (server caches the context per project),
then `POST /api/configs` with indices; the server builds the config with the current account's
cookies and saves it under `<data_dir>/configs/`. Cookies are never sent back to the browser.

## Key tech choices

- `ureq` (blocking) keeps the buy loop simple and deterministic; HTTP/2 + JA3 fingerprinting from Python is not ported yet.
- `governor` for rate limiting, `rsntp` for NTP, `pep440_rs` for versions, `wiremock` for tests — official/well-maintained crates instead of bespoke code. Custom code: ctoken (Bilibili-specific), backoff policy (a few lines), wiremock blocking adapter (sequenced responses + request recording for sync tests).
- Web: `axum` + `tower-http` (`ServeDir`) + `tokio-stream` for SSE (SSE over WebSocket: one-way log stream, auto-reconnect with `Last-Event-ID` built into `EventSource`). Blocking crates run in `spawn_blocking` / one thread per buy task.
- Frontend: official Vue tooling (`@vitejs/plugin-vue`, `vue-tsc`, `@vue/tsconfig`, `@vue/test-utils`), `@vueuse/core` for theme/interval, `qrcode` for login/payment QR. Plain CSS variables instead of a UI kit (six forms; keeps the bundle ~47 kB gzip).
- Tests: Vitest via `vp test` (happy-dom), Playwright on stable Google Chrome (`channel: "chrome"`, no browser download) against the real `btb-server` + `btb-mock-bilibili`; a context route aborts any non-127.0.0.1 request.
- No compatibility shims: invalid KV files are errors, no legacy-format migration.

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
configs/), `BTB_WEB_DIST`, `BTB_NOTIFY_BASE`, `BTB_RELEASES_URL`, `BTB_NTP_SERVERS` (`none` disables).

Point the client at another server (e.g. a local mock) with
`BTB_SHOW_BASE`, `BTB_PASSPORT_BASE`, `BTB_API_BASE`, `BTB_MALL_BASE`.

## Deploy

Local-only: `cargo build --release -p btb-server` + `vp run webui#build`, run the binary with
`BTB_WEB_DIST` pointing at the dist folder. Not packaged yet; the Python app (`python main.py` / Docker) remains the shipping version.
