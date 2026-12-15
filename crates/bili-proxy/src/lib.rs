//! Proxy pool management, provider API parsing, health state, cooldown and
//! connectivity testing (port of `util/proxy/*`).

pub mod api;
pub mod backoff;
pub mod clash;
pub mod manager;
pub mod state;
pub mod tester;

pub use api::{
    build_proxy_api_request, build_proxy_api_url, detect_proxy_api_profile, fetch_proxy_api,
    fetch_proxy_api_with, mask_proxy_api_url, normalize_proxy_api_protocol,
    parse_proxy_api_response, parse_proxy_api_response_text, ProxyApiError, ProxyApiProfile,
    ProxyApiRequest, ProxyApiResult,
};
pub use backoff::ProxyBackoff;
pub use clash::{ClashError, ClashManager, DEFAULT_MAX_CLASH_PROXY_PORTS};
pub use manager::{build_task_proxy_list, ProxyManager};
pub use state::{ProxyStateEntry, ProxyStateRegistry};
pub use tester::{test_proxy_connectivity, ProxyTestResult, ProxyTester};
