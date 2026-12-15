# Rust 重写进度 (Rust rewrite status)

`biliTickerBuy-rs` 是基于上游项目 [mikumifa/biliTickerBuy](https://github.com/mikumifa/biliTickerBuy) 进行的 Rust 化改造项目。从 `v0.1.0` 开始，Rust 版本（`crates/` Cargo workspace + `apps/webui`）作为本仓库的主发布版本，提供各平台预编译包和 Docker 镜像；Python 代码原地保留作为行为参考与对照实现。上游贡献历史完整保留，`upstream` 远程仅用于查看和同步上游的新功能与修复。
架构与发布流程见 [architecture.md](architecture.md)，安装方式见 [installation.md](installation.md)。

## 已移植 / 待移植

| Crate | 对应 Python | 已移植 | 待移植 |
|---|---|---|---|
| `bili-core` | `util/ErrorCodes.py` | 错误码表（含 80110656）、`format_attempt_result` | — |
| `bili-http` | `util/request/BiliRequest.py` | 阻塞 HTTP 客户端、可配置 base URL（`Endpoints`, `BTB_*_BASE`）、429 → `RateLimited`、非 JSON 识别、H2 客户端抽象与本地 fanout 连接池（`FanoutH2Client` / `DefaultH2Connection`）、JA3/JA4 指纹伪装（`ja3` 模块自实现 TLS 1.3 ClientHello + `ring` + `h2`，默认 `Ja3H2Client` 对 show.bilibili.com 的 HTTPS 请求启用，其他域名回退 `ureq`）、H2 协议错误/超时一次恢复、代理池与健康冷却、100001 回调 | — |
| `bili-time` | `util/TimeUtil.py` | NTP（`rsntp`）低延迟中位数、会员购 Date 校验、倒计时时钟（NTP 优先） | — |
| `bili-auth` | `CookieManager.py`, `KVDatabase.py`, `interface/auth.py` | 扫码登录（generate/poll）、nav 用户信息、多账号、TinyDB 格式 `cookies.json` | 短信登录（Python 版本身没有） |
| `bili-purchase` | `task/*`, `cptoken` | ctoken、prepare/createV2 循环、终止规则、支付信息、购票页闸门、倒计时；**新增**：预热阶段计时、共享令牌桶限速、900001/412/429 指数退避+抖动+Retry-After、100009 低频重试、多账号代理分配与同 IP 警告、抢票中途按随机 create 次数定时复检项目、100001 重置复检计数、代理 fan-out 配置字段 | — |
| `bili-notify` | `util/notifer/*`, `PushPlusUtil.py` | Bark / Server酱 Turbo / Server酱³ / PushPlus / Ntfy / MeoW / Telegram，同步重试 + 后台重发 + join | 音频提醒、Telegram 代理 |
| `bili-update` | `app_update.py` | GitHub release 选择（PEP 440，`pep440_rs`）；**新增**：本地自动更新（按平台选择安装包、`SHA256SUMS.txt` 校验、`.tar.gz`/`.zip` 安全解压、仅替换程序文件并保留配置/数据、macOS `.app` 重新签名） | — |
| `bili-config` | `interface/config.py` | 配置 JSON 读取 | 由选择生成配置、校验、BuyConfig env/CLI 层 |
| `bili-proxy` | `util/proxy/*` | 代理列表解析/轮换、代理 API 多服务商识别与响应解析、连通性测试与出口 IP、连续失败冷却与指数退避、任务代理列表构建；**新增**：内置 Clash/Mihomo 配置发现、独立辅助内核 + 每节点本机 HTTP 监听、B 站连通性探测与唯一出口 IP 代理池（`clash` 模块） | — |
| `bili-testkit` | — | wiremock 阻塞适配器（仅 127.0.0.1） | — |
| `btb-cli` | `main.py`, `app_cmd/*` | `btb errcode`, `--version` | 抢票命令 |
| `bili-project` | `interface/project.py`, `interface/config.py`, `tab/go.py` 预览 | 活动/票档/购票人/地址查询（getV2、infoByDate、link-goods 嘉宾票、新版 mall `items_detail` 归一化）、选择 → 配置生成、实名预览 | — |
| `btb-server` | `tab/*.py` 回调 + `app_cmd/*` 任务管理 | axum 本地 API（127.0.0.1）、按账号查询活动/生成配置、持久化任务卡片（`tasks.json`）与编辑/开始/停止/删除/导出配置、SSE 实时日志、线程任务 + 共享限速、推送设置/测试、代理设置/连通性测试/代理 API 获取、任务代理分配（均匀 / 队列 / 代理池并发）、任务级 Clash 独立节点开关（每任务独占一个健康节点监听端口）、更新检查与本地自动更新（本仓库 Releases；下载校验替换后以 `--restart` 沿用原端口重启，保留配置/数据）、校时、静态托管（自动查找可执行文件旁的 `web/`）、各平台发布打包与安装脚本 | 进程级任务隔离、音频提醒 |
| Web UI | `tab/*.py` (Gradio) | `apps/webui`（Vue 3 + TS，vite-plus）：抢票任务（合并账号登录与任务卡片；不显示当前账号，已登录账号控件与联系手机号作为同级表单项在最顶部并排显示且样式布局一致，点击已登录账号控件打开账号列表弹窗（各弹窗统一使用 UModal 自带右上角关闭按钮）；时间源与刷新列表按钮紧贴任务列表区域上方；“添加任务”位于任务列表内（空列表居中、非空时在网格末尾）；“添加账号”弹窗内简要展示已登录账号（昵称(UID)）、扫码登录/导入 Cookie 并在打开期间轮询登录状态；“添加任务”弹窗内选账号、查活动、选票档/购票人/地址、设置开抢时间与参数（新建/编辑均提供“使用 Clash 节点独立出口”开关，弹窗内显示端口上限提示与同账号/代理出口重叠警告；表单内容按草稿缓存，关闭后重开自动恢复，只有确认添加或点击“清空”才恢复默认值；活动链接或 ID 输入框默认留空，下拉菜单按“活动名称（ID xxx）”显示已查询过的活动并支持删除）；联系手机号/联系人姓名与电话缓存历史下拉并默认填充最近值（保存手机号按钮仅在编辑后可用，保存后显示“已保存”3 秒再恢复禁用）；任务卡片显示活动名称（超出省略并悬停查看全名）/票档/购票人/账号/请求间隔，卡片上提供编辑任务与开始/停止任务按钮，菜单保留导出配置/删除（运行中任务也可再次编辑，编辑弹窗提供“保存修改”与“保存并运行”按钮，后者保存后立即按新配置启动）；任务列表顶部显示代理出口重叠与同账号重复使用警告；点击卡片弹出实时日志）/ 日志 / 代理设置（含 Clash 端口上限设置与直连/均匀分配/代理池重叠警告） / 推送设置 / 检查更新（更新检查、发布说明/资源与“立即更新”自动替换并等待重启刷新） / 常见问题；每个标签页对应独立路由（`/tasks`、`/log`、`/proxy`、`/settings`、`/update`、`/problems`，`/` 与未知路径重定向到 `/tasks`，浏览器前进/后退与直接访问均同步当前标签，切换标签以 KeepAlive 保留各页状态，非当前页 DOM（含推送设置密码输入框）从文档移除以避免浏览器误判保存账号）；深色优先 + 浅色切换 | 多日期批量生成、日志文件下载 |

### 与 Python 的行为差异（有意为之）

- 倒计时使用 NTP 校正时间；会员购 Date 头（秒级精度）仅在 NTP 失败时使用。
- 所有 prepare / createV2 请求共用一个令牌桶（默认 ≥1000ms 间隔，WebUI 任务弹窗默认请求间隔亦为 1000ms），不再出现 30–50ms 一次的重新准备循环。
- 900001 / 900002 / 412 / 429 指数退避（基数 `rate_limit_delay`，上限 `max_backoff`，0–25% 抖动，遵守 `Retry-After`）。
- 80110656 / 100039（活动收摊）、100016（项目不可售）、100017（票种不可售）为终止码。
- KV 存储不再修复/迁移旧格式文件，非 TinyDB 格式直接报错。

## 测试映射 (Python → Rust)

由 `uv run scripts/test_mapping.py` 生成。

<!-- test-mapping:start -->
| Python test | Rust test | Status |
|---|---|---|
| `test_app_update.py::test_stable_channel_skips_prereleases` | `crates/bili-update/tests/update.rs::stable_channel_skips_prereleases` | ✅ |
| `test_app_update.py::test_prerelease_channel_selects_newest_version` | `crates/bili-update/tests/update.rs::prerelease_channel_selects_newest_version` | ✅ |
| `test_bili_request_h2_recovery.py::test_request_retries_once_after_h2_local_protocol_error` | `crates/bili-http/tests/h2_client.rs::test_request_retries_once_after_h2_local_protocol_error` | ✅ |
| `test_bili_request_h2_recovery.py::test_request_raises_connection_error_after_second_h2_local_protocol_error` | `crates/bili-http/tests/h2_client.rs::test_request_raises_connection_error_after_second_h2_local_protocol_error` | ✅ |
| `test_bili_request_h2_recovery.py::test_request_raises_connection_error_after_second_read_timeout` | `crates/bili-http/tests/h2_client.rs::test_request_raises_connection_error_after_second_read_timeout` | ✅ |
| `test_bili_request_maintenance.py::test_handle_100001_calls_registered_handler` | `crates/bili-http/tests/h2_client.rs::test_handle_100001_calls_registered_handler` | ✅ |
| `test_bili_request_maintenance.py::test_handle_100001_ignores_other_errno` | `crates/bili-http/tests/h2_client.rs::test_handle_100001_ignores_other_errno` | ✅ |
| `test_bili_request_rate_limit.py::test_request_raises_rate_limit_error` | `crates/bili-http/tests/mock_e2e.rs::request_raises_rate_limit_error` | ✅ |
| `test_buy_env_vars.py::test_env_applies_when_no_cli` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_env_vars.py::test_cli_overrides_env` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_env_vars.py::test_defaults_when_nothing_set` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_env_vars.py::test_btb_ntfy_url_now_effective_in_buy` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_env_vars.py::test_bool_env_applies` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_env_vars.py::test_bool_cli_true_overrides_env_absent` | — | ⏳ BuyConfig env/CLI layering not ported |
| `test_buy_prepare_token.py::test_extract_prepare_token_returns_none_when_missing` | `crates/bili-purchase/tests/helpers.rs::extract_prepare_token_returns_none_when_missing` | ✅ |
| `test_buy_prepare_token.py::test_extract_prepare_token_returns_string_when_present` | `crates/bili-purchase/tests/helpers.rs::extract_prepare_token_returns_string_when_present` | ✅ |
| `test_buy_refresh_count.py::test_trigger_after_target_count_then_resets` | `crates/bili-purchase/tests/buy_refresh_count.rs::trigger_after_target_count_then_resets` | ✅ |
| `test_buy_refresh_count.py::test_fetch_not_concurrent_with_create` | `crates/bili-purchase/tests/buy_refresh_count.rs::fetch_not_concurrent_with_create` | ✅ |
| `test_buy_refresh_count.py::test_disabled_when_max_zero` | `crates/bili-purchase/tests/buy_refresh_count.rs::disabled_when_max_zero` | ✅ |
| `test_buy_refresh_count.py::test_disabled_when_min_greater_than_max` | `crates/bili-purchase/tests/buy_refresh_count.rs::disabled_when_min_greater_than_max` | ✅ |
| `test_buy_refresh_count.py::test_100001_resets_counter` | `crates/bili-purchase/tests/buy_refresh_count.rs::test_100001_resets_counter` | ✅ |
| `test_buy_refresh_count.py::test_default_config_values` | `crates/bili-purchase/tests/buy_refresh_count.rs::test_default_config_values` | ✅ |
| `test_buy_reprepare_reason.py::test_format_reprepare_reason_includes_cause` | `crates/bili-purchase/tests/helpers.rs::format_reprepare_reason_includes_cause` | ✅ |
| `test_buy_time_sync.py::test_prepare_create_request_uses_calibrated_timestamp` | `crates/bili-purchase/tests/helpers.rs::prepare_create_request_uses_calibrated_timestamp` | ✅ |
| `test_buy_time_sync.py::test_wait_until_start_reports_warmup_failure_without_raising` | `crates/bili-purchase/tests/helpers.rs::wait_until_start_reports_warmup_failure_without_raising` | ✅ |
| `test_go_ticket_preview.py::test_ticket_preview_appends_buyer_document_type` | `crates/bili-project/tests/project.rs::ticket_preview_appends_buyer_document_type` | ✅ |
| `test_link_goods.py::test_one_bad_entry_does_not_hide_guests_and_sale_time_is_normalized` | `crates/bili-project/tests/project.rs::one_bad_entry_does_not_hide_guests_and_sale_time_is_normalized` | ✅ |
| `test_link_goods.py::test_date_refresh_includes_matching_guest_even_without_general_tickets` | `crates/bili-project/tests/project.rs::interface_date_selection_retains_child_project_and_link (date-filtered guest kept with no general screens)` | ✅ |
| `test_link_goods.py::test_interface_date_selection_retains_child_project_and_link` | `crates/bili-project/tests/project.rs::interface_date_selection_retains_child_project_and_link` | ✅ |
| `test_link_goods.py::test_missing_sale_start_uses_beijing_screen_timestamp` | `crates/bili-project/tests/project.rs::missing_sale_start_uses_beijing_screen_timestamp` | ✅ |
| `test_link_goods.py::test_web_config_generation_preserves_guest_ids_and_time` | `crates/bili-project/tests/project.rs::web_config_generation_preserves_guest_ids_and_time` | ✅ |
| `test_link_goods.py::test_all_dates_keeps_guest_options` | `crates/bili-project/tests/project.rs::all_dates_keeps_guest_options` | ✅ |
| `test_link_goods.py::test_guest_config_reaches_order_payload_without_parent_id_substitution` | `crates/bili-project/tests/project.rs::guest_config_reaches_order_payload_without_parent_id_substitution` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_task_proxy_list_includes_direct_when_enabled` | `crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_includes_direct_when_enabled` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_task_proxy_list_excludes_direct_when_disabled` | `crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_excludes_direct_when_disabled` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_task_proxy_list_can_require_configured_proxy` | `crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_can_require_configured_proxy` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_runtime_strategy_flows_into_buy_config` | `crates/bili-purchase/tests/local_fanout_config.rs::test_runtime_strategy_flows_into_buy_config` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_runtime_uses_default_h2_connections_per_source_ip` | `crates/bili-purchase/tests/local_fanout_config.rs::test_runtime_uses_default_h2_connections_per_source_ip` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_h2_client_constructor_uses_abstract_client_interface` | `crates/bili-http/tests/h2_client.rs::test_h2_client_constructor_uses_abstract_client_interface` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_h2_send_forwards_current_headers_and_resets_stale_values` | `crates/bili-http/tests/h2_client.rs::test_h2_send_forwards_current_headers_and_resets_stale_values` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_replace_proxy_pool_updates_h2_client_options` | `crates/bili-http/tests/h2_client.rs::test_replace_proxy_pool_updates_h2_client_options` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_builds_one_create_connection_per_proxy` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_builds_one_create_connection_per_proxy` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_can_use_direct_single_source` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_can_use_direct_single_source` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_detects_percent_encoded_create_v2_path` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_detects_percent_encoded_create_v2_path` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_prefers_success_from_one_round` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_prefers_success_from_one_round` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_returns_best_failure_after_one_round` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_returns_best_failure_after_one_round` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_prefers_900001_before_other_failures` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_prefers_900001_before_other_failures` | ✅ |
| `test_local_fanout_proxy_strategy.py::test_proxy_pool_fanout_raises_when_all_slots_fail_once` | `crates/bili-http/tests/h2_client.rs::test_proxy_pool_fanout_raises_when_all_slots_fail_once` | ✅ |
| `test_login_account_defaults.py::test_resolve_default_account_choice_prefers_active_uid` | `crates/bili-auth/tests/auth.rs::resolve_default_account_choice_prefers_active_uid` | ✅ |
| `test_login_account_defaults.py::test_resolve_default_account_choice_falls_back_to_first_choice` | `crates/bili-auth/tests/auth.rs::resolve_default_account_choice_falls_back_to_first_choice` | ✅ |
| `test_notifier_config_params.py::test_defaults_match_first_round` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_config_params.py::test_env_overrides_numeric_params` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_config_params.py::test_env_invalid_value_falls_back_to_default` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_config_params.py::test_cli_args_roundtrip_overrides` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_config_params.py::test_runtime_mapping_overrides` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_config_params.py::test_create_from_config_passes_timeout_tuple` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_config_params.py::test_send_message_uses_configured_timeout` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_config_params.py::test_notifier_base_default_timeout_is_module_default` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_config_params.py::test_send_all_sync_honors_configured_retries` | `crates/bili-notify/tests/notify.rs::send_once_sync_exhausts_retries_and_fails` | ✅ |
| `test_notifier_config_params.py::test_buy_resolves_notify_params_from_config` | — | ⏳ env/CLI/runtime config layering not ported yet |
| `test_notifier_exit_ordering.py::test_sync_send_runs_before_os_exit` | — | ⏳ process-exit ordering is Python/os._exit specific |
| `test_notifier_exit_ordering.py::test_sync_send_completes_even_when_daemon_would_be_killed` | — | ⏳ process-exit ordering is Python/os._exit specific |
| `test_notifier_join_all.py::test_join_all_waits_for_push_to_complete` | `crates/bili-notify/tests/notify.rs::join_all_waits_for_push_and_times_out` | ✅ |
| `test_notifier_join_all.py::test_join_all_blocks_until_thread_finishes` | `crates/bili-notify/tests/notify.rs::join_all_waits_for_push_and_times_out` | ✅ |
| `test_notifier_join_all.py::test_join_all_timeout_does_not_block_forever` | `crates/bili-notify/tests/notify.rs::join_all_waits_for_push_and_times_out` | ✅ |
| `test_notifier_join_all.py::test_join_all_no_notifiers_returns_immediately` | `crates/bili-notify/tests/notify.rs::join_all_waits_for_push_and_times_out` | ✅ |
| `test_notifier_sync_send.py::test_send_once_sync_succeeds_first_try` | `crates/bili-notify/tests/notify.rs::send_once_sync_succeeds_first_try` | ✅ |
| `test_notifier_sync_send.py::test_send_once_sync_retries_then_succeeds` | `crates/bili-notify/tests/notify.rs::send_once_sync_retries_then_succeeds` | ✅ |
| `test_notifier_sync_send.py::test_send_once_sync_exhausts_retries_and_fails` | `crates/bili-notify/tests/notify.rs::send_once_sync_exhausts_retries_and_fails` | ✅ |
| `test_notifier_sync_send.py::test_send_all_sync_all_success` | `crates/bili-notify/tests/notify.rs::send_all_sync_all_success_all_fail_partial_and_none` | ✅ |
| `test_notifier_sync_send.py::test_send_all_sync_all_fail` | `crates/bili-notify/tests/notify.rs::send_all_sync_all_success_all_fail_partial_and_none` | ✅ |
| `test_notifier_sync_send.py::test_send_all_sync_partial` | `crates/bili-notify/tests/notify.rs::send_all_sync_all_success_all_fail_partial_and_none` | ✅ |
| `test_notifier_sync_send.py::test_send_all_sync_no_notifiers` | `crates/bili-notify/tests/notify.rs::send_all_sync_all_success_all_fail_partial_and_none` | ✅ |
| `test_notifier_sync_send.py::test_ntfy_send_has_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_serverchan_turbo_has_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_serverchan3_has_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_bark_has_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_pushplus_has_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_non_2xx_raises_and_triggers_retry` | `crates/bili-notify/tests/notify.rs::send_once_sync_retries_then_succeeds` | ✅ |
| `test_notifier_sync_send.py::test_resolve_timeout_from_config` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_sync_send.py::test_resolve_timeout_falls_back_on_invalid` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_sync_send.py::test_notifier_uses_configured_timeout` | — | ⏳ per-channel timeout tests: timeouts are applied once on the shared HTTP agent |
| `test_notifier_sync_send.py::test_resolve_notify_retry_params_from_config` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_sync_send.py::test_resolve_notify_retry_params_fallback` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_sync_send.py::test_notifier_config_cli_defaults` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_telegram.py::test_telegram_default_timeout` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_telegram.py::test_telegram_uses_configured_timeout` | `crates/bili-notify/tests/notify.rs::telegram_payload_and_timeout` | ✅ |
| `test_notifier_telegram.py::test_telegram_http_proxy_passed` | — | ⏳ telegram HTTP proxy not ported (proxy layer pending) |
| `test_notifier_telegram.py::test_create_from_config_registers_telegram_with_global_timeout` | `crates/bili-notify/tests/notify.rs::config_defaults_timeouts_and_registration` | ✅ |
| `test_notifier_telegram.py::test_ntfy_and_telegram_both_registered_and_covered_by_send_all_sync` | `crates/bili-notify/tests/notify.rs::send_all_sync_all_success_all_fail_partial_and_none` | ✅ |
| `test_notifier_ui_advanced_params.py::test_config_tab_imports` | `apps/webui/src/views/views.test.ts › SettingsTab loads, edits and saves settings` | ✅ |
| `test_notifier_ui_advanced_params.py::test_notify_advanced_callbacks_write_correct_db_keys` | `crates/btb-server/tests/api.rs::settings_roundtrip_update_and_time (camelCase db keys)` | ✅ |
| `test_notifier_ui_advanced_params.py::test_notify_advanced_callbacks_reject_invalid_values` | `crates/btb-server/tests/api.rs::settings_reject_invalid_values_without_writing` | ✅ |
| `test_page_gate.py::test_normalize_given_mobile_ticket_link_removes_tracking_parameters` | `crates/bili-purchase/tests/helpers.rs::normalize_given_mobile_ticket_link_removes_tracking_parameters` | ✅ |
| `test_page_gate.py::test_normalize_desktop_ticket_link_to_mobile_page` | `crates/bili-purchase/tests/helpers.rs::normalize_desktop_ticket_link_to_mobile_page` | ✅ |
| `test_page_gate.py::test_page_check_uses_mobile_page_and_detects_immediate_buy_button` | `crates/bili-purchase/tests/helpers.rs::page_check_uses_mobile_page_and_detects_immediate_buy_button` | ✅ |
| `test_page_gate.py::test_page_check_uses_mobile_page_state_when_html_is_a_client_shell` | `crates/bili-purchase/tests/helpers.rs::page_check_uses_mobile_page_state_when_html_is_a_client_shell` | ✅ |
| `test_page_gate.py::test_no_start_time_waits_for_the_button_before_returning` | `crates/bili-purchase/tests/helpers.rs::no_start_time_waits_for_the_button_before_returning` | ✅ |
| `test_page_gate.py::test_page_gate_timeout_prevents_the_buy_flow_from_continuing` | `crates/bili-purchase/tests/helpers.rs::page_gate_timeout_prevents_the_buy_flow_from_continuing` | ✅ |
| `test_page_gate.py::test_page_gate_settings_are_loaded_and_forwarded_to_cli` | — | ⏳ BuyConfig/CLI args not ported yet |
| `test_payment_result_fields.py::test_build_payment_result_contains_order_and_code_urls` | `crates/bili-purchase/tests/helpers.rs::build_payment_result_contains_order_and_code_urls` | ✅ |
| `test_payment_result_fields.py::test_build_payment_result_with_fallback_keeps_order_detail_url` | `crates/bili-purchase/tests/helpers.rs::build_payment_result_with_fallback_keeps_order_detail_url` | ✅ |
| `test_payment_result_fields.py::test_collect_payment_fields_from_event_reads_new_fields` | `crates/bili-purchase/tests/helpers.rs::payment_result_serializes_ui_fields (event → JSON fields)` | ✅ |
| `test_project_ticket_renovation.py::test_ticket_renovation_link_extracts_project_id` | `crates/bili-project/tests/project_renovation.rs::ticket_renovation_link_extracts_project_id` | ✅ |
| `test_project_ticket_renovation.py::test_new_ticket_renovation_payload_normalizes_camel_case_ticket_fields` | `crates/bili-project/tests/project_renovation.rs::new_ticket_renovation_payload_normalizes_camel_case_ticket_fields` | ✅ |
| `test_project_ticket_renovation.py::test_new_ticket_renovation_ticket_list_produces_order_option` | `crates/bili-project/tests/project_renovation.rs::new_ticket_renovation_ticket_list_produces_order_option` | ✅ |
| `test_proxy_api_provider.py::test_build_proxy_api_url_preserves_existing_provider_demo_params` | `crates/bili-proxy/tests/proxy_api_provider.rs::build_proxy_api_url_preserves_existing_provider_demo_params` | ✅ |
| `test_proxy_api_provider.py::test_build_proxy_api_url_fills_blank_known_params_only` | `crates/bili-proxy/tests/proxy_api_provider.rs::build_proxy_api_url_fills_blank_known_params_only` | ✅ |
| `test_proxy_api_provider.py::test_detect_proxy_api_profile_by_common_provider_hosts` | `crates/bili-proxy/tests/proxy_api_provider.rs::detect_proxy_api_profile_by_common_provider_hosts` | ✅ |
| `test_proxy_api_provider.py::test_build_proxy_api_request_adds_profile_specific_missing_params` | `crates/bili-proxy/tests/proxy_api_provider.rs::build_proxy_api_request_adds_profile_specific_missing_params` | ✅ |
| `test_proxy_api_provider.py::test_build_proxy_api_request_does_not_add_params_for_unknown_provider` | `crates/bili-proxy/tests/proxy_api_provider.rs::build_proxy_api_request_does_not_add_params_for_unknown_provider` | ✅ |
| `test_proxy_api_provider.py::test_parse_youdaili_success_response_as_http_proxy` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_youdaili_success_response_as_http_proxy` | ✅ |
| `test_proxy_api_provider.py::test_parse_youdaili_success_response_as_socks_proxy` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_youdaili_success_response_as_socks_proxy` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_keeps_auth_from_standard_url` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_keeps_auth_from_standard_url` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_keeps_auth_from_host_port_user_pass` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_keeps_auth_from_host_port_user_pass` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_keeps_auth_from_object_fields` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_keeps_auth_from_object_fields` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_merges_auth_fields_with_proxy_field` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_merges_auth_fields_with_proxy_field` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_keeps_auth_for_socks5_url` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_keeps_auth_for_socks5_url` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_text_extracts_plain_lines` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_text_extracts_plain_lines` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_text_extracts_csv_like_rows` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_text_extracts_csv_like_rows` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_walks_nested_provider_payloads` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_walks_nested_provider_payloads` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_accepts_json_list_root` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_accepts_json_list_root` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_auto_defaults_bare_proxy_to_http` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_auto_defaults_bare_proxy_to_http` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_auto_keeps_explicit_proxy_scheme` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_auto_keeps_explicit_proxy_scheme` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_extracts_more_proxy_fields_and_ttl_metadata` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_extracts_more_proxy_fields_and_ttl_metadata` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_text_accepts_xml_payload` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_text_accepts_xml_payload` | ✅ |
| `test_proxy_api_provider.py::test_parse_proxy_api_response_detects_provider_failure_codes` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_proxy_api_response_detects_provider_failure_codes` | ✅ |
| `test_proxy_api_provider.py::test_parse_zdaye_success_code_10001_as_success` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_zdaye_success_code_10001_as_success` | ✅ |
| `test_proxy_api_provider.py::test_fetch_proxy_api_parses_text_response` | `crates/bili-proxy/tests/proxy_api_provider.rs::fetch_proxy_api_parses_text_response` | ✅ |
| `test_proxy_api_provider.py::test_fetch_proxy_api_result_can_replace_proxy_manager_pool` | `crates/bili-proxy/tests/proxy_api_provider.rs::fetch_proxy_api_result_can_replace_proxy_manager_pool` | ✅ |
| `test_proxy_api_provider.py::test_mask_proxy_api_url_redacts_sensitive_query_values` | `crates/bili-proxy/tests/proxy_api_provider.rs::mask_proxy_api_url_redacts_sensitive_query_values` | ✅ |
| `test_proxy_api_provider.py::test_parse_youdaili_failure_response_raises` | `crates/bili-proxy/tests/proxy_api_provider.rs::parse_youdaili_failure_response_raises` | ✅ |
| `test_settings_ticket_selection.py::test_submit_ticket_id_resets_stale_selection_values` | — | ⏳ Gradio-state specific: Vue resets selection on every query; account-switch context check not ported |
| `test_settings_ticket_selection.py::test_submit_ticket_id_keeps_dates_when_account_data_is_unavailable` | — | ⏳ Gradio-state specific: Vue resets selection on every query; account-switch context check not ported |
| `test_settings_ticket_selection.py::test_has_invalid_index_detects_stale_buyer_selection` | `crates/bili-project/tests/project.rs::project_id_extraction_and_validation_errors (out-of-range ticket/buyer index rejected)` | ✅ |
| `test_settings_ticket_selection.py::test_submit_all_rejects_ticket_context_from_previous_account` | — | ⏳ Gradio-state specific: Vue resets selection on every query; account-switch context check not ported |
| `test_task_log_controls.py::test_is_task_running_treats_posix_zombie_as_stopped` | — | ⏳ POSIX process control: Rust runs tasks as threads (stop covered by btb-server api.rs::stop_task_ends_as_stopped) |
| `test_task_log_controls.py::test_terminate_task_falls_back_to_process_signal_when_group_denied` | — | ⏳ POSIX process control: Rust runs tasks as threads (stop covered by btb-server api.rs::stop_task_ends_as_stopped) |
| `test_task_log_controls.py::test_terminate_task_returns_message_when_signal_permission_denied` | — | ⏳ POSIX process control: Rust runs tasks as threads (stop covered by btb-server api.rs::stop_task_ends_as_stopped) |
| `test_task_log_controls.py::test_stop_all_running_tasks_stops_only_active_pid_entries` | — | ⏳ POSIX process control: Rust runs tasks as threads (stop covered by btb-server api.rs::stop_task_ends_as_stopped) |
| `test_time_util.py::test_current_time_ms_applies_local_minus_reference_offset` | `crates/bili-time/tests/time_util.rs::current_time_ms_applies_local_minus_reference_offset` | ✅ |
| `test_time_util.py::test_time_service_now_uses_calibrated_reference_time` | `crates/bili-time/tests/time_util.rs::time_service_now_uses_calibrated_reference_time` | ✅ |
| `test_time_util.py::test_countdown_now_prefers_bili_date_check` | `crates/bili-time/tests/time_util.rs::countdown_now_prefers_ntp_over_bili_date_check (behaviour changed: NTP first)` | ✅ |
| `test_time_util.py::test_compute_ntp_sample_uses_low_delay_median` | `crates/bili-time/tests/time_util.rs::compute_ntp_sample_uses_low_delay_median` | ✅ |
| `test_time_util.py::test_compute_ntp_sample_returns_fast_primary_without_backup_calls` | `crates/bili-time/tests/time_util.rs::compute_ntp_sample_returns_fast_primary_without_backup_calls` | ✅ |
| `test_time_util.py::test_compute_bili_time_check_parses_http_date` | `crates/bili-time/tests/time_util.rs::compute_bili_time_check_parses_http_date` | ✅ |

**117/146** Python tests have a Rust equivalent.
<!-- test-mapping:end -->

### 新增测试（Python 未覆盖）

- `bili-http/tests/h2_client.rs`：100001 回调、H2 本地协议错误/读取超时一次恢复、抽象 H2 客户端接口、头/cookie 同步与过期值重置、代理池替换、fanout 连接池建立/直连源/百分号编码路径/一轮成功选择/失败优先级。
- `bili-purchase/tests/buy_refresh_count.rs`、`local_fanout_config.rs`：随机 create 计数复检调度、100001 重置、关闭条件、默认值、fanout 策略配置字段。
- `bili-proxy/tests/proxy_manager.rs`、`proxy_api_provider.rs`：代理解析/脱敏/冷却/退避/测试格式化、任务代理列表、供应商 URL 构建与响应解析（JSON/XML/文本/认证/失败码）。
- `bili-project/tests/project_renovation.rs`：新版 mall `items_detail` 归一化与旧接口回退。
- `bili-purchase/tests/flow_e2e.rs`：完整抢票流程 e2e（成功、重试、token 过期重新准备、100048/100003 终止、412/429/改价、轮次耗尽、defaultBBR、连接失败、购票页闸门放行/超时、停止标志）。
- `bili-purchase/tests/diagnosis_e2e.rs`：日志诊断回归（900001→100009→80110656 脚本序列、412 突发退避 + Retry-After、无 token 重新准备限速、跨账号共享限速器、预热阶段计时 + 准时开抢、登录失效中止、多账号代理分配）。
- `bili-purchase/tests/helpers.rs`：ctoken 字节布局、状态模拟、时间解析、格式化、链接校验、购票页错误分支。
- `bili-auth/tests/auth.rs`：扫码成功/失效/超时/生成重试、nav 去重、TinyDB 读写、非法文件。
- `bili-time/tests/time_util.rs`：NTP 全部失败、坏 Date 头、对本地 UDP SNTP 服务器的真实 rsntp 往返。
- `bili-notify/tests/notify.rs`：各渠道 payload、ntfy 认证与非 ASCII 标题、MeoW status 校验。
- `bili-http/tests/mock_e2e.rs`：cookie/JSON 发送、412 非 JSON、404、连接失败。

- `bili-project/tests/project.rs`：项目 ID 解析、选择校验错误、完整查询上下文 e2e（运费、展示文案、地址拼接、文件名）。
- `btb-server/tests/api.rs`：API e2e（扫码登录 → 生成配置 → 抢票成功 + cookie 透传、按选中账号查询活动并创建任务卡片、编辑/运行中编辑/重新开始/导出配置/删除任务与校验错误、SSE 回放、校验/错误路径、设置读写与非法值、代理设置读写/归一化/校验、代理 API 获取与脱敏、代理连通性测试、关闭直连且无代理时拒绝启动、更新检查、停止任务）。
- `bili-http/tests/mock_e2e.rs::repeated_headers_are_collected_once_each`：重复 Set-Cookie 不再重复收集（修复 bug）。
- `apps/webui` Vitest（40）：日志缓冲去重/上限、级别/格式化/过滤、SSE 订阅、API 客户端编码/错误/代理接口/任务草稿接口、时间校验、主题切换、各 Tab 组件（含任务卡片、添加/编辑弹窗及其草稿缓存与清空、运行中任务编辑与保存并运行、切换账号保留弹窗内容、活动下拉按名称与 ID 展示及删除、日志弹窗、代理设置保存/测试/API 获取、历史输入默认填充/筛选/新增/删除）。
- `apps/webui/e2e`（Playwright, Chrome, 5）：主题首次跟随系统与明暗切换持久化；扫码登录 → 添加任务弹窗选择账号/查询/选票档 → 任务卡片 → 点击卡片实时日志弹窗 → 菜单导出/编辑/重新开始/删除 → 支付二维码；推送设置持久化；更新检查 + 常见问题；多日期活动查询后校验日期下拉并可通过关闭按钮/Esc 关闭任务弹窗。浏览器拦截所有非 127.0.0.1 请求并断言为空。

所有网络测试只访问 `127.0.0.1`（wiremock 随机端口或本地 UDP），不访问任何线上地址。
