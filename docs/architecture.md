# Architecture

## Overview

biliTickerBuy buys tickets on Bilibili 会员购 (show.bilibili.com). The repo is
being rewritten from Python (Gradio UI, kept in place at the repo root as the
reference/working version) to a Rust Cargo workspace under `crates/`. A Vue 3 web
UI (`apps/webui`, pnpm + vite-plus) served by a local Rust HTTP API is planned
but not started yet.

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
| `bili-config` | Ticket config JSON model (generation from selection pending) |
| `bili-proxy` | Proxy list parsing/rotation (provider APIs pending) |
| `bili-testkit` | Dev-only blocking adapter over `wiremock` for loopback e2e tests |
| `btb-cli` | `btb` binary (currently `errcode`, `--version`) |

Dependency direction: `btb-cli` → `bili-purchase` → (`bili-auth`, `bili-time`, `bili-http`, `bili-core`); `bili-notify`/`bili-update` → `bili-http`. Nothing depends on `btb-cli`.

## Buy data flow

1. Config JSON (from the 配置 tab / later the web UI) → `Buyer::new` extracts cookies, stringifies `buyer_info`/`deliver_info`.
2. **Pre-arm** (before sale time): nav login check → project `getV2` (hot-project flag) → connection warm-up → NTP sync; each stage emits a `timing` event.
3. **Wait** on the NTP-corrected clock (`TimeUtilClock`), optional page gate (mobile page HTML / `items_detail/info canClick`); logs fire lateness.
4. **Prepare** (`/api/ticket/order/prepare`) with a prepare ctoken → token/ptoken.
5. **createV2** batches (fresh ctoken per batch) until success / terminal code / token expiry (re-prepare) / retry limit.
6. Every prepare/create request passes the shared `SharedLimiter`; throttling responses back off exponentially with jitter and `Retry-After`.
7. Success → `getPayParam` → `PaymentResult` (falls back to order detail URL) → notifications.

Events (`BuyEvent`, serde-serialisable) are pushed to a callback so a CLI or SSE endpoint can stream them.

## Key tech choices

- `ureq` (blocking) keeps the buy loop simple and deterministic; HTTP/2 + JA3 fingerprinting from Python is not ported yet.
- `governor` for rate limiting, `rsntp` for NTP, `pep440_rs` for versions, `wiremock` for tests — official/well-maintained crates instead of bespoke code. Custom code: ctoken (Bilibili-specific), backoff policy (a few lines), wiremock blocking adapter (sequenced responses + request recording for sync tests).
- No compatibility shims: invalid KV files are errors, no legacy-format migration.

## Run / build / test

```bash
cargo build --workspace
cargo test --workspace          # all network tests hit 127.0.0.1 only
cargo run -p btb-cli -- errcode 100009
uv run scripts/test_mapping.py  # regenerate the Python→Rust test table
```

Point the client at another server (e.g. a local mock) with
`BTB_SHOW_BASE`, `BTB_PASSPORT_BASE`, `BTB_API_BASE`, `BTB_MALL_BASE`.

## Deploy

Not deployed yet; the Python app (`python main.py` / Docker) remains the shipping version.
