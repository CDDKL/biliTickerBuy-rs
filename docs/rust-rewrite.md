# Rust 重写进度 (Rust rewrite status)

Python 代码原地保留作为参考与当前可用版本；Rust 代码位于 `crates/`（Cargo workspace）。

| Crate | 对应 Python | 已移植 | 待移植 |
|---|---|---|---|
| `bili-core` | `util/ErrorCodes.py` | 错误码表、`format_attempt_result` 等 | 公共类型、`util/TimeUtil.py`（时间同步） |
| `bili-auth` | `util/request/CookieManager.py` | `Account`、`parse_cookie_list`、Cookie header | `cookies.json` KV 存储读写、多账号管理、扫码/短信登录、用户信息拉取 |
| `bili-config` | `tab/config.py`, `interface/config.py` | 配置 JSON 加载（保留未知字段） | 完整 schema、校验 |
| `bili-notify` | `util/notifer/*` | Bark / Server酱 Turbo / Server酱³ / Telegram 请求构造 | 实际 HTTP 发送、重复推送循环、ntfy、MeoW、PushPlus、音频提醒 |
| `bili-proxy` | `util/proxy/*` | 代理列表解析与轮换 | 退避、测试、代理 API 提供方、状态 |
| `bili-purchase` | `task/*` | 下单返回码分类（成功/重试/重新准备/停止） | prepare/createV2 下单流程、token(`cptoken`)、page gate、HTTP/2 客户端 (`util/h2client`) |
| `btb-cli` | `main.py`, `app_cmd/*` | `btb errcode`, `--version` | 抢票命令、参数、Web UI（`tab/*`）替代方案 |

里程碑 1：`cargo build` / `cargo test` 通过 ✅
