# /// script
# requires-python = ">=3.11"
# ///
"""Generate the Python → Rust test mapping table for docs/rust-rewrite.md.

Usage: uv run scripts/test_mapping.py > /dev/null  (rewrites the table in place)
"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOC = ROOT / "docs" / "rust-rewrite.md"

# python file → (rust test file, {python test: rust test or None}, note for unmapped)
P = "crates/bili-purchase/tests/helpers.rs"
T = "crates/bili-time/tests/time_util.rs"
N = "crates/bili-notify/tests/notify.rs"
PR = "crates/bili-project/tests/project.rs"
API = "crates/btb-server/tests/api.rs"
MAP: dict[str, tuple[str, dict[str, str | None], str]] = {
    "test_link_goods.py": (PR, {
        "test_one_bad_entry_does_not_hide_guests_and_sale_time_is_normalized": "one_bad_entry_does_not_hide_guests_and_sale_time_is_normalized",
        "test_date_refresh_includes_matching_guest_even_without_general_tickets": "interface_date_selection_retains_child_project_and_link (date-filtered guest kept with no general screens)",
        "test_interface_date_selection_retains_child_project_and_link": "interface_date_selection_retains_child_project_and_link",
        "test_missing_sale_start_uses_beijing_screen_timestamp": "missing_sale_start_uses_beijing_screen_timestamp",
        "test_web_config_generation_preserves_guest_ids_and_time": "web_config_generation_preserves_guest_ids_and_time",
        "test_all_dates_keeps_guest_options": "all_dates_keeps_guest_options",
        "test_guest_config_reaches_order_payload_without_parent_id_substitution": "guest_config_reaches_order_payload_without_parent_id_substitution",
    }, ""),
    "test_go_ticket_preview.py": (PR, {"test_ticket_preview_appends_buyer_document_type": "ticket_preview_appends_buyer_document_type"}, ""),
    "test_notifier_ui_advanced_params.py": (API, {
        "test_config_tab_imports": "apps/webui/src/views/views.test.ts › SettingsTab loads, edits and saves settings",
        "test_notify_advanced_callbacks_write_correct_db_keys": "settings_roundtrip_update_and_time (camelCase db keys)",
        "test_notify_advanced_callbacks_reject_invalid_values": "settings_reject_invalid_values_without_writing",
    }, ""),
    "test_settings_ticket_selection.py": (PR, {
        "test_submit_ticket_id_resets_stale_selection_values": None,
        "test_submit_ticket_id_keeps_dates_when_account_data_is_unavailable": None,
        "test_has_invalid_index_detects_stale_buyer_selection": "project_id_extraction_and_validation_errors (out-of-range ticket/buyer index rejected)",
        "test_submit_all_rejects_ticket_context_from_previous_account": None,
    }, "Gradio-state specific: Vue resets selection on every query; account-switch context check not ported"),
    "test_time_util.py": (T, {
        "test_current_time_ms_applies_local_minus_reference_offset": "current_time_ms_applies_local_minus_reference_offset",
        "test_time_service_now_uses_calibrated_reference_time": "time_service_now_uses_calibrated_reference_time",
        "test_countdown_now_prefers_bili_date_check": "countdown_now_prefers_ntp_over_bili_date_check (behaviour changed: NTP first)",
        "test_compute_ntp_sample_uses_low_delay_median": "compute_ntp_sample_uses_low_delay_median",
        "test_compute_ntp_sample_returns_fast_primary_without_backup_calls": "compute_ntp_sample_returns_fast_primary_without_backup_calls",
        "test_compute_bili_time_check_parses_http_date": "compute_bili_time_check_parses_http_date",
    }, ""),
    "test_buy_prepare_token.py": (P, {
        "test_extract_prepare_token_returns_none_when_missing": "extract_prepare_token_returns_none_when_missing",
        "test_extract_prepare_token_returns_string_when_present": "extract_prepare_token_returns_string_when_present",
    }, ""),
    "test_buy_reprepare_reason.py": (P, {"test_format_reprepare_reason_includes_cause": "format_reprepare_reason_includes_cause"}, ""),
    "test_buy_time_sync.py": (P, {
        "test_prepare_create_request_uses_calibrated_timestamp": "prepare_create_request_uses_calibrated_timestamp",
        "test_wait_until_start_reports_warmup_failure_without_raising": "wait_until_start_reports_warmup_failure_without_raising",
    }, ""),
    "test_page_gate.py": (P, {
        "test_normalize_given_mobile_ticket_link_removes_tracking_parameters": "normalize_given_mobile_ticket_link_removes_tracking_parameters",
        "test_normalize_desktop_ticket_link_to_mobile_page": "normalize_desktop_ticket_link_to_mobile_page",
        "test_page_check_uses_mobile_page_and_detects_immediate_buy_button": "page_check_uses_mobile_page_and_detects_immediate_buy_button",
        "test_page_check_uses_mobile_page_state_when_html_is_a_client_shell": "page_check_uses_mobile_page_state_when_html_is_a_client_shell",
        "test_no_start_time_waits_for_the_button_before_returning": "no_start_time_waits_for_the_button_before_returning",
        "test_page_gate_timeout_prevents_the_buy_flow_from_continuing": "page_gate_timeout_prevents_the_buy_flow_from_continuing",
        "test_page_gate_settings_are_loaded_and_forwarded_to_cli": None,
    }, "BuyConfig/CLI args not ported yet"),
    "test_payment_result_fields.py": (P, {
        "test_build_payment_result_contains_order_and_code_urls": "build_payment_result_contains_order_and_code_urls",
        "test_build_payment_result_with_fallback_keeps_order_detail_url": "build_payment_result_with_fallback_keeps_order_detail_url",
        "test_collect_payment_fields_from_event_reads_new_fields": "payment_result_serializes_ui_fields (event → JSON fields)",
    }, ""),
    "test_bili_request_rate_limit.py": ("crates/bili-http/tests/mock_e2e.rs", {"test_request_raises_rate_limit_error": "request_raises_rate_limit_error"}, ""),
    "test_login_account_defaults.py": ("crates/bili-auth/tests/auth.rs", {
        "test_resolve_default_account_choice_prefers_active_uid": "resolve_default_account_choice_prefers_active_uid",
        "test_resolve_default_account_choice_falls_back_to_first_choice": "resolve_default_account_choice_falls_back_to_first_choice",
    }, ""),
    "test_app_update.py": ("crates/bili-update/tests/update.rs", {
        "test_stable_channel_skips_prereleases": "stable_channel_skips_prereleases",
        "test_prerelease_channel_selects_newest_version": "prerelease_channel_selects_newest_version",
    }, ""),
    "test_notifier_sync_send.py": (N, {
        "test_send_once_sync_succeeds_first_try": "send_once_sync_succeeds_first_try",
        "test_send_once_sync_retries_then_succeeds": "send_once_sync_retries_then_succeeds",
        "test_send_once_sync_exhausts_retries_and_fails": "send_once_sync_exhausts_retries_and_fails",
        "test_send_all_sync_all_success": "send_all_sync_all_success_all_fail_partial_and_none",
        "test_send_all_sync_all_fail": "send_all_sync_all_success_all_fail_partial_and_none",
        "test_send_all_sync_partial": "send_all_sync_all_success_all_fail_partial_and_none",
        "test_send_all_sync_no_notifiers": "send_all_sync_all_success_all_fail_partial_and_none",
        "test_non_2xx_raises_and_triggers_retry": "send_once_sync_retries_then_succeeds",
        "test_resolve_timeout_from_config": "config_defaults_timeouts_and_registration",
        "test_resolve_timeout_falls_back_on_invalid": "config_defaults_timeouts_and_registration",
        "test_resolve_notify_retry_params_from_config": "config_defaults_timeouts_and_registration",
        "test_resolve_notify_retry_params_fallback": "config_defaults_timeouts_and_registration",
        "test_notifier_config_cli_defaults": "config_defaults_timeouts_and_registration",
    }, "per-channel timeout tests: timeouts are applied once on the shared HTTP agent"),
    "test_notifier_telegram.py": (N, {
        "test_telegram_default_timeout": "config_defaults_timeouts_and_registration",
        "test_telegram_uses_configured_timeout": "telegram_payload_and_timeout",
        "test_create_from_config_registers_telegram_with_global_timeout": "config_defaults_timeouts_and_registration",
        "test_ntfy_and_telegram_both_registered_and_covered_by_send_all_sync": "send_all_sync_all_success_all_fail_partial_and_none",
    }, "telegram HTTP proxy not ported (proxy layer pending)"),
    "test_notifier_join_all.py": (N, {
        "test_join_all_waits_for_push_to_complete": "join_all_waits_for_push_and_times_out",
        "test_join_all_blocks_until_thread_finishes": "join_all_waits_for_push_and_times_out",
        "test_join_all_timeout_does_not_block_forever": "join_all_waits_for_push_and_times_out",
        "test_join_all_no_notifiers_returns_immediately": "join_all_waits_for_push_and_times_out",
    }, ""),
    "test_notifier_config_params.py": (N, {
        "test_defaults_match_first_round": "config_defaults_timeouts_and_registration",
        "test_send_message_uses_configured_timeout": "config_defaults_timeouts_and_registration",
        "test_notifier_base_default_timeout_is_module_default": "config_defaults_timeouts_and_registration",
        "test_send_all_sync_honors_configured_retries": "send_once_sync_exhausts_retries_and_fails",
    }, "env/CLI/runtime config layering not ported yet"),
    "test_bili_request_h2_recovery.py": ("crates/bili-http/tests/h2_client.rs", {
        "test_request_retries_once_after_h2_local_protocol_error": "test_request_retries_once_after_h2_local_protocol_error",
        "test_request_raises_connection_error_after_second_h2_local_protocol_error": "test_request_raises_connection_error_after_second_h2_local_protocol_error",
        "test_request_raises_connection_error_after_second_read_timeout": "test_request_raises_connection_error_after_second_read_timeout",
    }, ""),
    "test_bili_request_maintenance.py": ("crates/bili-http/tests/h2_client.rs", {
        "test_handle_100001_calls_registered_handler": "test_handle_100001_calls_registered_handler",
        "test_handle_100001_ignores_other_errno": "test_handle_100001_ignores_other_errno",
    }, ""),
    "test_buy_refresh_count.py": ("crates/bili-purchase/tests/buy_refresh_count.rs", {
        "test_trigger_after_target_count_then_resets": "trigger_after_target_count_then_resets",
        "test_fetch_not_concurrent_with_create": "fetch_not_concurrent_with_create",
        "test_disabled_when_max_zero": "disabled_when_max_zero",
        "test_disabled_when_min_greater_than_max": "disabled_when_min_greater_than_max",
        "test_100001_resets_counter": "test_100001_resets_counter",
        "test_default_config_values": "test_default_config_values",
    }, "rate_limit_delay default is 300ms in Rust (shared token bucket diff)"),
    "test_local_fanout_proxy_strategy.py": ("crates/bili-http/tests/h2_client.rs", {
        "test_task_proxy_list_includes_direct_when_enabled": "crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_includes_direct_when_enabled",
        "test_task_proxy_list_excludes_direct_when_disabled": "crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_excludes_direct_when_disabled",
        "test_task_proxy_list_can_require_configured_proxy": "crates/bili-proxy/tests/proxy_manager.rs::test_task_proxy_list_can_require_configured_proxy",
        "test_runtime_strategy_flows_into_buy_config": "crates/bili-purchase/tests/local_fanout_config.rs::test_runtime_strategy_flows_into_buy_config",
        "test_runtime_uses_default_h2_connections_per_source_ip": "crates/bili-purchase/tests/local_fanout_config.rs::test_runtime_uses_default_h2_connections_per_source_ip",
        "test_h2_client_constructor_uses_abstract_client_interface": "test_h2_client_constructor_uses_abstract_client_interface",
        "test_h2_send_forwards_current_headers_and_resets_stale_values": "test_h2_send_forwards_current_headers_and_resets_stale_values",
        "test_replace_proxy_pool_updates_h2_client_options": "test_replace_proxy_pool_updates_h2_client_options",
        "test_proxy_pool_fanout_builds_one_create_connection_per_proxy": "test_proxy_pool_fanout_builds_one_create_connection_per_proxy",
        "test_proxy_pool_fanout_can_use_direct_single_source": "test_proxy_pool_fanout_can_use_direct_single_source",
        "test_proxy_pool_fanout_detects_percent_encoded_create_v2_path": "test_proxy_pool_fanout_detects_percent_encoded_create_v2_path",
        "test_proxy_pool_fanout_prefers_success_from_one_round": "test_proxy_pool_fanout_prefers_success_from_one_round",
        "test_proxy_pool_fanout_returns_best_failure_after_one_round": "test_proxy_pool_fanout_returns_best_failure_after_one_round",
        "test_proxy_pool_fanout_prefers_900001_before_other_failures": "test_proxy_pool_fanout_prefers_900001_before_other_failures",
        "test_proxy_pool_fanout_raises_when_all_slots_fail_once": "test_proxy_pool_fanout_raises_when_all_slots_fail_once",
    }, ""),
    "test_project_ticket_renovation.py": ("crates/bili-project/tests/project_renovation.rs", {
        "test_ticket_renovation_link_extracts_project_id": "ticket_renovation_link_extracts_project_id",
        "test_new_ticket_renovation_payload_normalizes_camel_case_ticket_fields": "new_ticket_renovation_payload_normalizes_camel_case_ticket_fields",
        "test_new_ticket_renovation_ticket_list_produces_order_option": "new_ticket_renovation_ticket_list_produces_order_option",
    }, ""),
    "test_proxy_api_provider.py": ("crates/bili-proxy/tests/proxy_api_provider.rs", {
        "test_build_proxy_api_url_preserves_existing_provider_demo_params": "build_proxy_api_url_preserves_existing_provider_demo_params",
        "test_build_proxy_api_url_fills_blank_known_params_only": "build_proxy_api_url_fills_blank_known_params_only",
        "test_detect_proxy_api_profile_by_common_provider_hosts": "detect_proxy_api_profile_by_common_provider_hosts",
        "test_build_proxy_api_request_adds_profile_specific_missing_params": "build_proxy_api_request_adds_profile_specific_missing_params",
        "test_build_proxy_api_request_does_not_add_params_for_unknown_provider": "build_proxy_api_request_does_not_add_params_for_unknown_provider",
        "test_parse_youdaili_success_response_as_http_proxy": "parse_youdaili_success_response_as_http_proxy",
        "test_parse_youdaili_success_response_as_socks_proxy": "parse_youdaili_success_response_as_socks_proxy",
        "test_parse_proxy_api_keeps_auth_from_standard_url": "parse_proxy_api_keeps_auth_from_standard_url",
        "test_parse_proxy_api_keeps_auth_from_host_port_user_pass": "parse_proxy_api_keeps_auth_from_host_port_user_pass",
        "test_parse_proxy_api_keeps_auth_from_object_fields": "parse_proxy_api_keeps_auth_from_object_fields",
        "test_parse_proxy_api_merges_auth_fields_with_proxy_field": "parse_proxy_api_merges_auth_fields_with_proxy_field",
        "test_parse_proxy_api_keeps_auth_for_socks5_url": "parse_proxy_api_keeps_auth_for_socks5_url",
        "test_parse_proxy_api_response_text_extracts_plain_lines": "parse_proxy_api_response_text_extracts_plain_lines",
        "test_parse_proxy_api_response_text_extracts_csv_like_rows": "parse_proxy_api_response_text_extracts_csv_like_rows",
        "test_parse_proxy_api_response_walks_nested_provider_payloads": "parse_proxy_api_response_walks_nested_provider_payloads",
        "test_parse_proxy_api_response_accepts_json_list_root": "parse_proxy_api_response_accepts_json_list_root",
        "test_parse_proxy_api_response_auto_defaults_bare_proxy_to_http": "parse_proxy_api_response_auto_defaults_bare_proxy_to_http",
        "test_parse_proxy_api_response_auto_keeps_explicit_proxy_scheme": "parse_proxy_api_response_auto_keeps_explicit_proxy_scheme",
        "test_parse_proxy_api_response_extracts_more_proxy_fields_and_ttl_metadata": "parse_proxy_api_response_extracts_more_proxy_fields_and_ttl_metadata",
        "test_parse_proxy_api_response_text_accepts_xml_payload": "parse_proxy_api_response_text_accepts_xml_payload",
        "test_parse_proxy_api_response_detects_provider_failure_codes": "parse_proxy_api_response_detects_provider_failure_codes",
        "test_parse_zdaye_success_code_10001_as_success": "parse_zdaye_success_code_10001_as_success",
        "test_fetch_proxy_api_parses_text_response": "fetch_proxy_api_parses_text_response",
        "test_fetch_proxy_api_result_can_replace_proxy_manager_pool": "fetch_proxy_api_result_can_replace_proxy_manager_pool",
        "test_mask_proxy_api_url_redacts_sensitive_query_values": "mask_proxy_api_url_redacts_sensitive_query_values",
        "test_parse_youdaili_failure_response_raises": "parse_youdaili_failure_response_raises",
    }, ""),
}
NOTES = {
            "test_buy_env_vars.py": "BuyConfig env/CLI layering not ported",
            "test_notifier_exit_ordering.py": "process-exit ordering is Python/os._exit specific",
            "test_task_log_controls.py": "POSIX process control: Rust runs tasks as threads (stop covered by btb-server api.rs::stop_task_ends_as_stopped)",
}

rows = ["| Python test | Rust test | Status |", "|---|---|---|"]
total = ported = 0
for f in sorted((ROOT / "tests").glob("test_*.py")):
    names = re.findall(r"^def (test_\w+)", f.read_text(encoding="utf-8"), re.M)
    rust_file, mapping, note = MAP.get(f.name, ("", {}, NOTES.get(f.name, "")))
    for n in names:
        total += 1
        target = mapping.get(n)
        if target:
            ported += 1
            ref = target if target.startswith(("apps/", "crates/")) else f"{rust_file}::{target}"
            rows.append(f"| `{f.name}::{n}` | `{ref}` | ✅ |")
        else:
            rows.append(f"| `{f.name}::{n}` | — | ⏳ {note or 'pending'} |")
table = "\n".join(rows) + f"\n\n**{ported}/{total}** Python tests have a Rust equivalent.\n"

start, end = "<!-- test-mapping:start -->", "<!-- test-mapping:end -->"
doc = DOC.read_text(encoding="utf-8")
pre, rest = doc.split(start, 1)
_, post = rest.split(end, 1)
DOC.write_text(f"{pre}{start}\n{table}{end}{post}", encoding="utf-8")
print(f"{ported}/{total}")
