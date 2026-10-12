//! Time sync (port of `util/TimeUtil.py`).
//!
//! Offset sign convention (same as Python): `offset = local - reference` seconds.
use bili_http::BiliClient;
use std::net::UdpSocket;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DEFAULT_NTP_SERVERS: &[&str] = &[
    "ntp.aliyun.com",
    "ntp.tencent.com",
    "cn.ntp.org.cn",
    "time.cloudflare.com",
];

/// Reference-time ms: `base_ms - offset*1000`.
pub fn current_time_ms(timeoffset: f64, base_ms: i64) -> i64 {
    (base_ms as f64 - timeoffset * 1000.0) as i64
}

pub trait Clock: Send + Sync {
    /// Unix seconds.
    fn now(&self) -> f64;
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
}
pub struct SystemClock;
impl Clock for SystemClock {
    fn now(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
    }
}

/// NTP response as `ntplib` reports it: `offset = reference - local`.
#[derive(Debug, Clone, Copy)]
pub struct NtpResponse {
    pub offset: f64,
    pub delay: f64,
}

pub trait NtpClient: Send + Sync {
    fn request(&self, server: &str, timeout: Duration) -> Result<NtpResponse, String>;
}

/// Minimal SNTPv4 client over UDP port 123 (`server` may include `:port`).
pub struct SntpClient;
impl NtpClient for SntpClient {
    fn request(&self, server: &str, timeout: Duration) -> Result<NtpResponse, String> {
        let addr = if server.contains(':') {
            server.to_string()
        } else {
            format!("{server}:123")
        };
        let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        sock.set_read_timeout(Some(timeout))
            .map_err(|e| e.to_string())?;
        let mut pkt = [0u8; 48];
        pkt[0] = 0x23; // LI=0, VN=4, Mode=3
        let t1 = SystemClock.now();
        sock.send_to(&pkt, &addr).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 48];
        let (n, _) = sock.recv_from(&mut buf).map_err(|e| e.to_string())?;
        let t4 = SystemClock.now();
        if n < 48 {
            return Err("short NTP packet".into());
        }
        let ts = |o: usize| {
            let s = u32::from_be_bytes(buf[o..o + 4].try_into().unwrap()) as f64;
            let f = u32::from_be_bytes(buf[o + 4..o + 8].try_into().unwrap()) as f64 / 4294967296.0;
            s + f - 2_208_988_800.0
        };
        let (t2, t3) = (ts(32), ts(40));
        Ok(NtpResponse {
            offset: ((t2 - t1) + (t3 - t4)) / 2.0,
            delay: (t4 - t1) - (t3 - t2),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimeSyncSample {
    pub source: String,
    pub offset: f64,
    pub delay: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BiliTimeCheck {
    pub offset_center: f64,
    pub delay: f64,
    pub date_header: String,
    pub status_code: u16,
    pub source_url: String,
}
impl BiliTimeCheck {
    pub fn uncertainty_seconds(&self) -> f64 {
        0.5 + self.delay / 2.0
    }
}

pub struct TimeUtil {
    pub ntp_servers: Vec<String>,
    pub bili_time_url: String,
    pub clock: Arc<dyn Clock>,
    pub ntp: Arc<dyn NtpClient>,
    pub timeoffset: f64,
    pub time_source: String,
    pub last_bili_check: Option<BiliTimeCheck>,
}

impl TimeUtil {
    pub fn new(show_base: &str) -> Self {
        Self {
            ntp_servers: DEFAULT_NTP_SERVERS.iter().map(|s| s.to_string()).collect(),
            bili_time_url: format!(
                "{}/api/ticket/project/listV2",
                show_base.trim_end_matches('/')
            ),
            clock: Arc::new(SystemClock),
            ntp: Arc::new(SntpClient),
            timeoffset: 0.0,
            time_source: "local".into(),
            last_bili_check: None,
        }
    }

    pub fn compute_ntp_sample(
        &self,
        attempts_per_server: usize,
        timeout: Duration,
        primary_delay_threshold: f64,
    ) -> Option<TimeSyncSample> {
        let mut samples = Vec::new();
        for (i, server) in self.ntp_servers.iter().enumerate() {
            for attempt in 0..attempts_per_server {
                match self.ntp.request(server, timeout) {
                    Ok(r) => {
                        samples.push(TimeSyncSample {
                            source: server.clone(),
                            offset: -r.offset,
                            delay: r.delay,
                        });
                        if i == 0
                            && r.delay <= primary_delay_threshold
                            && self.ntp_servers.len() > 1
                        {
                            return samples.into_iter().next();
                        }
                        break;
                    }
                    Err(_) => {
                        if attempt + 1 < attempts_per_server {
                            self.clock.sleep(Duration::from_millis(200))
                        }
                    }
                }
            }
        }
        if samples.is_empty() {
            return None;
        }
        samples.sort_by(|a, b| a.delay.partial_cmp(&b.delay).unwrap());
        samples.truncate(samples.len().clamp(1, 3));
        let mut offs: Vec<f64> = samples.iter().map(|s| s.offset).collect();
        offs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = offs.len();
        let median = if n % 2 == 1 {
            offs[n / 2]
        } else {
            (offs[n / 2 - 1] + offs[n / 2]) / 2.0
        };
        let best = &samples[0];
        Some(TimeSyncSample {
            source: best.source.clone(),
            offset: median,
            delay: best.delay,
        })
    }

    pub fn compute_timeoffset(&self) -> String {
        match self.compute_ntp_sample(1, Duration::from_millis(1200), 0.2) {
            Some(s) => format!("{:.5}", s.offset),
            None => "error".into(),
        }
    }

    pub fn compute_bili_time_check(
        &mut self,
        client: &BiliClient,
        url: Option<&str>,
        attempts: usize,
    ) -> Option<BiliTimeCheck> {
        let source_url = url.unwrap_or(&self.bili_time_url).to_string();
        let mut checks = Vec::new();
        for _ in 0..attempts {
            let t0 = self.clock.now();
            let resp = match client.get_with(
                &source_url,
                &[("Cache-Control", "no-cache"), ("Pragma", "no-cache")],
            ) {
                Ok(r) => r,
                Err(bili_http::HttpError::RateLimited(r)) => r,
                Err(_) => continue,
            };
            let t1 = self.clock.now();
            let Some(date) = resp.header("Date").map(str::to_string) else {
                continue;
            };
            let Some(server_second) = parse_http_date(&date) else {
                continue;
            };
            checks.push(BiliTimeCheck {
                offset_center: (t0 + t1) / 2.0 - (server_second + 0.5),
                delay: t1 - t0,
                date_header: date,
                status_code: resp.status,
                source_url: source_url.clone(),
            });
            self.clock.sleep(Duration::from_millis(100));
        }
        let best = checks
            .into_iter()
            .min_by(|a, b| a.delay.partial_cmp(&b.delay).unwrap())?;
        self.last_bili_check = Some(best.clone());
        Some(best)
    }

    pub fn set_timeoffset(&mut self, v: &str) {
        match v.parse::<f64>() {
            Ok(o) if v != "error" => {
                self.timeoffset = o;
                self.time_source = "ntp".into();
            }
            _ => {
                self.timeoffset = 0.0;
                self.time_source = "local".into();
            }
        }
    }

    pub fn sync_time(&mut self, client: Option<&BiliClient>) {
        match self.compute_ntp_sample(1, Duration::from_millis(1200), 0.2) {
            Some(s) => {
                self.timeoffset = s.offset;
                self.time_source = format!("ntp:{}", s.source);
            }
            None => self.set_timeoffset("error"),
        }
        if let Some(c) = client {
            self.compute_bili_time_check(c, None, 3);
        }
    }

    pub fn now(&self) -> f64 {
        self.clock.now() - self.timeoffset
    }
    pub fn countdown_now(&self) -> f64 {
        match &self.last_bili_check {
            Some(c) => self.clock.now() - c.offset_center,
            None => self.now(),
        }
    }
    pub fn countdown_time_source(&self) -> &str {
        if self.last_bili_check.is_some() {
            "bili-date"
        } else {
            &self.time_source
        }
    }
    pub fn current_time_ms(&self) -> i64 {
        current_time_ms(self.timeoffset, (self.clock.now() * 1000.0) as i64)
    }
}

pub fn parse_http_date(s: &str) -> Option<f64> {
    httpdate::parse_http_date(s)
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_secs_f64())
}

/// Clock for tests: returns the given ticks in order, then repeats the last; `sleep` is a no-op.
pub struct FakeClock(pub std::sync::Mutex<Vec<f64>>);
impl FakeClock {
    pub fn new(ticks: Vec<f64>) -> Self {
        Self(std::sync::Mutex::new(ticks))
    }
}
impl Clock for FakeClock {
    fn now(&self) -> f64 {
        let mut v = self.0.lock().unwrap();
        if v.len() > 1 {
            v.remove(0)
        } else {
            v[0]
        }
    }
    fn sleep(&self, _: Duration) {}
}
