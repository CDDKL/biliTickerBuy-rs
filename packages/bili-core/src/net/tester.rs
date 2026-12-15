//! Proxy connectivity tester with exit-IP detection and result formatting
//! (port of `util/proxy/ProxyTester.py`).

use crate::net::manager::ProxyManager;
use serde::{Deserialize, Serialize};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const NAV_URL: &str = "https://api.bilibili.com/x/web-interface/nav";
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 Edg/126.0.0.0";

/// Result of testing one proxy or direct connection.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProxyTestResult {
    pub proxy: String,
    pub status: String,
    pub response_time: Option<f64>,
    pub error: Option<String>,
    pub ip_info: Option<String>,
}

/// Connectivity tester for a proxy pool.
#[derive(Debug, Clone)]
pub struct ProxyTester {
    pub timeout: u64,
    pub nav_url: String,
    pub resolve_ip_info: bool,
}

impl ProxyTester {
    /// Creates a tester with the given timeout in seconds and default Bilibili
    /// navigation / exit-IP endpoints.
    pub fn new(timeout: u64) -> Self {
        Self {
            timeout,
            nav_url: NAV_URL.to_string(),
            resolve_ip_info: true,
        }
    }

    /// Creates a tester with a custom navigation endpoint and optional exit-IP
    /// lookup (used to keep offline server tests fully local).
    pub fn with_options(timeout: u64, nav_url: String, resolve_ip_info: bool) -> Self {
        Self {
            timeout,
            nav_url,
            resolve_ip_info,
        }
    }

    /// Validates that a proxy has a supported scheme and contains a port.
    pub fn validate_proxy_format(proxy: &str) -> bool {
        let trimmed = proxy.trim();
        if trimmed.is_empty() {
            return false;
        }
        let supported = ["http://", "https://", "socks5://", "socks4://"]
            .iter()
            .any(|prefix| trimmed.starts_with(prefix));
        if !supported {
            return false;
        }
        trimmed
            .split_once("://")
            .map(|(_, rest)| rest.contains(':'))
            .unwrap_or(false)
    }

    /// Tests a single proxy (or `none`/`direct`) for connectivity and exit IP.
    pub fn test_single_proxy(&self, proxy: &str) -> ProxyTestResult {
        let display = ProxyManager::mask_proxy_value(proxy);
        let mut result = ProxyTestResult {
            proxy: if display.is_empty() {
                proxy.to_string()
            } else {
                display
            },
            status: "failed".to_string(),
            response_time: None,
            error: None,
            ip_info: None,
        };
        let normalized = ProxyManager::normalize_proxy_value(proxy);
        if normalized != "none" && !Self::validate_proxy_format(&normalized) {
            result.error = Some("代理格式无效".to_string());
            return result;
        }
        let agent = match self.build_agent(&normalized) {
            Ok(agent) => agent,
            Err(_) => {
                result.error = Some("代理服务器错误或无法连接".to_string());
                return result;
            }
        };
        let start = Instant::now();
        match agent
            .get(&self.nav_url)
            .set("user-agent", BROWSER_UA)
            .timeout(Duration::from_secs(self.timeout))
            .call()
        {
            Ok(response) => {
                let elapsed_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
                let status = response.status();
                if status == 200 {
                    result.status = "success".to_string();
                    result.response_time = Some(elapsed_ms);
                    result.ip_info = if self.resolve_ip_info {
                        Some(self.get_ip_info(&agent))
                    } else {
                        None
                    };
                } else {
                    result.status = "partial".to_string();
                    result.response_time = Some(elapsed_ms);
                    result.error = Some(format!("B站连接失败: HTTP {status}"));
                    result.ip_info = if self.resolve_ip_info {
                        Some(self.get_ip_info(&agent))
                    } else {
                        None
                    };
                }
            }
            Err(ureq::Error::Status(code, _)) => {
                let elapsed_ms = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
                result.status = "partial".to_string();
                result.response_time = Some(elapsed_ms);
                result.error = Some(format!("B站连接失败: HTTP {code}"));
                result.ip_info = if self.resolve_ip_info {
                    Some(self.get_ip_info(&agent))
                } else {
                    None
                };
            }
            Err(ureq::Error::Transport(transport)) => {
                let message = transport.to_string();
                let lowered = message.to_lowercase();
                if lowered.contains("timed out") || lowered.contains("timeout") {
                    result.error = Some(format!("连接超时 (>{})s", self.timeout));
                } else if lowered.contains("proxy") {
                    result.error = Some("代理连接失败".to_string());
                } else {
                    result.error = Some("网络连接失败".to_string());
                }
            }
        }
        result
    }

    /// Builds a ureq agent configured with the target proxy (or direct).
    fn build_agent(&self, proxy: &str) -> Result<ureq::Agent, String> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(self.timeout))
            .user_agent(BROWSER_UA);
        if proxy != "none" {
            let parsed = ureq::Proxy::new(proxy).map_err(|e| e.to_string())?;
            builder = builder.proxy(parsed);
        }
        Ok(builder.build())
    }

    /// Fetches the exit IP (and optional city/ISP) through the given agent.
    pub fn get_ip_info(&self, agent: &ureq::Agent) -> String {
        struct Service {
            name: &'static str,
            url: &'static str,
            parser: fn(&serde_json::Value) -> (String, String, String),
        }
        fn parse_bilibili(data: &serde_json::Value) -> (String, String, String) {
            let inner = data.get("data");
            let get = |key: &str| {
                inner
                    .and_then(|v| v.get(key))
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知")
                    .to_string()
            };
            (get("addr"), get("city"), get("isp"))
        }
        fn parse_ip_api(data: &serde_json::Value) -> (String, String, String) {
            let get = |key: &str| {
                data.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知")
                    .to_string()
            };
            (get("query"), get("city"), get("isp"))
        }
        fn parse_wtf(data: &serde_json::Value) -> (String, String, String) {
            let get = |key: &str| {
                data.get(key)
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知")
                    .to_string()
            };
            (
                get("YourFuckingIPAddress"),
                get("YourFuckingCity"),
                get("YourFuckingISP"),
            )
        }
        fn parse_ipify(data: &serde_json::Value) -> (String, String, String) {
            (
                data.get("ip")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知")
                    .to_string(),
                "未知".to_string(),
                "未知".to_string(),
            )
        }
        fn parse_httpbin(data: &serde_json::Value) -> (String, String, String) {
            (
                data.get("origin")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未知")
                    .to_string(),
                "未知".to_string(),
                "未知".to_string(),
            )
        }
        let services = [
            Service {
                name: "api.bilibili.com",
                url: "https://api.bilibili.com/x/web-interface/zone",
                parser: parse_bilibili,
            },
            Service {
                name: "ip-api.com",
                url: "http://ip-api.com/json/",
                parser: parse_ip_api,
            },
            Service {
                name: "ipv4.wtfismyip.com",
                url: "https://ipv4.wtfismyip.com/json",
                parser: parse_wtf,
            },
            Service {
                name: "ipv6.wtfismyip.com",
                url: "https://ipv6.wtfismyip.com/json",
                parser: parse_wtf,
            },
            Service {
                name: "api4.ipify.org",
                url: "https://api4.ipify.org?format=json",
                parser: parse_ipify,
            },
            Service {
                name: "api6.ipify.org",
                url: "https://api6.ipify.org?format=json",
                parser: parse_ipify,
            },
            Service {
                name: "httpbin.org",
                url: "http://httpbin.org/ip",
                parser: parse_httpbin,
            },
        ];
        let mut ip = "未知".to_string();
        let mut city = "未知".to_string();
        let mut isp = "未知".to_string();
        let mut sources: Vec<&str> = Vec::new();
        for service in services {
            if ip != "未知" {
                break;
            }
            let Ok(response) = agent
                .get(service.url)
                .timeout(Duration::from_secs(3))
                .call()
            else {
                continue;
            };
            if response.status() != 200 {
                continue;
            }
            let Ok(body) = response.into_string() else {
                continue;
            };
            let Ok(data) = serde_json::from_str::<serde_json::Value>(&body) else {
                continue;
            };
            let (parsed_ip, parsed_city, parsed_isp) = (service.parser)(&data);
            if parsed_ip != "未知" {
                ip = parsed_ip;
            }
            if parsed_city != "未知" {
                city = parsed_city;
            }
            if parsed_isp != "未知" {
                isp = parsed_isp;
            }
            sources.push(service.name);
        }
        if ip != "未知" {
            if city == "未知" && isp == "未知" {
                if let Ok(response) = agent
                    .get(&format!("http://ip-api.com/json/{ip}"))
                    .timeout(Duration::from_secs(3))
                    .call()
                {
                    if response.status() == 200 {
                        if let Ok(body) = response.into_string() {
                            let data = serde_json::from_str::<serde_json::Value>(&body)
                                .unwrap_or(serde_json::Value::Null);
                            if let Some(value) = data.get("city").and_then(|v| v.as_str()) {
                                city = value.to_string();
                            }
                            if let Some(value) = data.get("isp").and_then(|v| v.as_str()) {
                                isp = value.to_string();
                            }
                            sources.push("ip-api.com");
                        }
                    }
                }
            }
            let location = if city != "未知" || isp != "未知" {
                format!(" ({city}, {isp})")
            } else {
                String::new()
            };
            return format!(
                "{ip}{location}, 数据来源: {}",
                sources.join(", ")
            );
        }
        "IP获取失败".to_string()
    }

    /// Tests every proxy in the pool concurrently and returns results in pool
    /// order (direct connection first).
    pub fn test_proxy_list(&self, proxy_string: &str, max_workers: usize) -> Vec<ProxyTestResult> {
        let mut proxy_list = ProxyManager::parse_proxy_list(Some(proxy_string), true);
        if proxy_list.is_empty() {
            proxy_list.push("none".to_string());
        }
        let workers = max_workers.max(1);
        let (tx, rx) = mpsc::channel::<(usize, ProxyTestResult)>();
        let mut handles = Vec::new();
        let chunk_size = proxy_list.len().div_ceil(workers).max(1);
        for (chunk_index, chunk) in proxy_list.chunks(chunk_size).enumerate() {
            let tx = tx.clone();
            let tester = self.clone();
            let chunk_vec: Vec<(usize, String)> = chunk
                .iter()
                .enumerate()
                .map(|(i, proxy)| (chunk_index * chunk_size + i, proxy.clone()))
                .collect();
            let handle = std::thread::spawn(move || {
                for (index, proxy) in chunk_vec {
                    let result = tester.test_single_proxy(&proxy);
                    let _ = tx.send((index, result));
                }
            });
            handles.push(handle);
        }
        drop(tx);
        let mut indexed: Vec<(usize, ProxyTestResult)> = rx.iter().collect();
        for handle in handles {
            let _ = handle.join();
        }
        indexed.sort_by_key(|(index, _)| *index);
        indexed.into_iter().map(|(_, result)| result).collect()
    }

    /// Formats test results into a Chinese readable report.
    pub fn format_test_results(results: &[ProxyTestResult]) -> String {
        let mut output = Vec::new();
        output.push("代理连通性测试结果:".to_string());
        output.push("=".repeat(50));
        let mut success_count = 0;
        for (i, result) in results.iter().enumerate() {
            let proxy = &result.proxy;
            let status = result.status.as_str();
            let response_time = result
                .response_time
                .map(|t| format!("{t}ms"))
                .unwrap_or_default();
            let error = result.error.clone().unwrap_or_default();
            let ip_info = result.ip_info.clone().unwrap_or_default();
            if status == "success" {
                output.push(format!("✅ [{}] {proxy}", i + 1));
                output.push(format!("    响应时间: {response_time}"));
                if !ip_info.is_empty() && ip_info != "IP获取失败" {
                    output.push(format!("    出口IP: {ip_info}"));
                }
                success_count += 1;
            } else if status == "partial" {
                output.push(format!("⚠️  [{}] {proxy}", i + 1));
                output.push(format!("    响应时间: {response_time}"));
                if !ip_info.is_empty() && ip_info != "IP获取失败" {
                    output.push(format!("    出口IP: {ip_info}"));
                }
                output.push(format!("    警告: {error}"));
            } else {
                output.push(format!("❌ [{}] {proxy}", i + 1));
                output.push(format!("    错误: {error}"));
            }
            output.push(String::new());
        }
        output.push("=".repeat(50));
        output.push(format!(
            "测试统计: {success_count}/{} 个代理可用",
            results.len()
        ));
        output.join("\n")
    }
}

/// Tests a proxy string and returns the formatted report.
pub fn test_proxy_connectivity(proxy_string: &str, timeout: u64) -> String {
    let tester = ProxyTester::new(timeout);
    let results = tester.test_proxy_list(proxy_string, 5);
    ProxyTester::format_test_results(&results)
}
