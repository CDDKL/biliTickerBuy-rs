//! Ports of tests/test_time_util.py plus extra offline cases.
use bili_http::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer};
use bili_time::*;
use std::collections::HashMap;
use std::net::UdpSocket;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

struct MapNtp {
    map: HashMap<String, NtpResponse>,
    calls: Mutex<Vec<String>>,
}
impl NtpClient for MapNtp {
    fn request(&self, s: &str, _: Duration) -> Result<NtpResponse, String> {
        self.calls.lock().unwrap().push(s.into());
        self.map.get(s).copied().ok_or_else(|| "down".into())
    }
}
fn util_with(servers: &[&str], ntp: MapNtp, clock: Vec<f64>) -> (TimeUtil, Arc<MapNtp>) {
    let ntp = Arc::new(ntp);
    let mut t = TimeUtil::new("http://127.0.0.1:9");
    t.ntp_servers = servers.iter().map(|s| s.to_string()).collect();
    t.ntp = ntp.clone();
    t.clock = Arc::new(FakeClock::new(clock));
    (t, ntp)
}
fn ntp(entries: &[(&str, f64, f64)]) -> MapNtp {
    MapNtp {
        map: entries
            .iter()
            .map(|(s, o, d)| {
                (
                    s.to_string(),
                    NtpResponse {
                        offset: *o,
                        delay: *d,
                    },
                )
            })
            .collect(),
        calls: Mutex::default(),
    }
}

#[test]
fn current_time_ms_applies_local_minus_reference_offset() {
    assert_eq!(current_time_ms(0.25, 1_000), 750);
    assert_eq!(current_time_ms(-0.25, 1_000), 1_250);
}

#[test]
fn time_service_now_uses_calibrated_reference_time() {
    let (mut t, _) = util_with(&["a"], ntp(&[]), vec![100.5]);
    t.set_timeoffset("0.25000");
    approx(t.now(), 100.25);
    assert_eq!(t.current_time_ms(), 100_250);
}

#[test]
fn countdown_now_prefers_ntp_over_bili_date_check() {
    // Changed from Python (which preferred the 1s-precision Date header): fire on NTP time.
    let (mut t, _) = util_with(&["a"], ntp(&[]), vec![100.5]);
    t.set_timeoffset("0.25000");
    t.last_bili_check = Some(BiliTimeCheck {
        offset_center: 0.75,
        delay: 0.1,
        date_header: "Sun, 28 Jun 2026 09:43:08 GMT".into(),
        status_code: 412,
        source_url: "x".into(),
    });
    approx(t.countdown_now(), 100.25);
    assert_eq!(t.countdown_time_source(), "ntp");
    // NTP failed → fall back to the bili Date check
    t.set_timeoffset("error");
    approx(t.countdown_now(), 99.75);
    assert_eq!(t.countdown_time_source(), "bili-date");
}

#[test]
fn compute_ntp_sample_uses_low_delay_median() {
    let (t, _) = util_with(
        &["slow.example", "fast-a.example", "fast-b.example"],
        ntp(&[
            ("slow.example", -0.8, 0.5),
            ("fast-a.example", -0.2, 0.02),
            ("fast-b.example", -0.24, 0.03),
        ]),
        vec![0.0],
    );
    let s = t
        .compute_ntp_sample(1, Duration::from_secs(1), 0.2)
        .unwrap();
    assert_eq!(s.source, "fast-a.example");
    approx(s.offset, 0.24);
}

#[test]
fn compute_ntp_sample_returns_fast_primary_without_backup_calls() {
    let (t, n) = util_with(
        &["primary.example", "backup.example"],
        ntp(&[
            ("primary.example", -0.2, 0.02),
            ("backup.example", 0.0, 0.01),
        ]),
        vec![0.0],
    );
    let s = t
        .compute_ntp_sample(1, Duration::from_secs(1), 0.2)
        .unwrap();
    assert_eq!(s.source, "primary.example");
    approx(s.offset, 0.2);
    assert_eq!(*n.calls.lock().unwrap(), vec!["primary.example"]);
}

#[test]
fn compute_bili_time_check_parses_http_date() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/api/ticket/project/listV2",
        vec![MockResponse::status(412).header("Date", "Sun, 28 Jun 2026 09:43:08 GMT")],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let (mut t, _) = util_with(&["a"], ntp(&[]), vec![1782639788.0, 1782639788.1]);
    t.bili_time_url = format!("{}/api/ticket/project/listV2", s.url());
    let check = t.compute_bili_time_check(&c, None, 1).unwrap();
    let server_second = parse_http_date("Sun, 28 Jun 2026 09:43:08 GMT").unwrap();
    approx(
        check.offset_center,
        (1782639788.0 + 1782639788.1) / 2.0 - (server_second + 0.5),
    );
    approx(check.uncertainty_seconds(), 0.55);
    assert_eq!(check.status_code, 412);
    assert_eq!(s.requests()[0].header("cache-control"), Some("no-cache"));
}

// ---- supplementary ----
#[test]
fn ntp_all_fail_gives_error_and_local_source() {
    let (mut t, _) = util_with(&["a", "b"], ntp(&[]), vec![10.0]);
    assert_eq!(t.compute_timeoffset(), "error");
    t.sync_time(None);
    assert_eq!(t.time_source, "local");
    assert_eq!(t.timeoffset, 0.0);
}

#[test]
fn bili_check_skips_bad_date_and_unreachable() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/t",
        vec![
            MockResponse::json("{}").header("Date", "not a date"),
            MockResponse::json("{}").header("Date", "garbage"),
        ],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let (mut t, _) = util_with(&["a"], ntp(&[]), vec![1.0]);
    assert!(t
        .compute_bili_time_check(&c, Some(&format!("{}/t", s.url())), 2)
        .is_none());
    assert!(t.last_bili_check.is_none());
    let dead = BiliClient::new(Endpoints::all("http://127.0.0.1:9"));
    assert!(t
        .compute_bili_time_check(&dead, Some("http://127.0.0.1:9/t"), 1)
        .is_none());
}

#[test]
fn sntp_client_talks_to_local_udp_server() {
    let srv = UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = srv.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut buf = [0u8; 48];
        let (_, from) = srv.recv_from(&mut buf).unwrap();
        let now = SystemClock.now() + 2.0 + 2_208_988_800.0; // server is 2s ahead
        let mut out = [0u8; 48];
        out[0] = 0x24; // LI=0 VN=4 mode=server
        out[1] = 1; // stratum
        out[12..16].copy_from_slice(b"LOCL");
        out[24..32].copy_from_slice(&buf[40..48]); // originate = client transmit
        for o in [16usize, 32, 40] {
            out[o..o + 4].copy_from_slice(&(now.trunc() as u32).to_be_bytes());
            out[o + 4..o + 8].copy_from_slice(&((now.fract() * 4294967296.0) as u32).to_be_bytes());
        }
        srv.send_to(&out, from).unwrap();
    });
    let r = SntpClient.request(&addr, Duration::from_secs(2)).unwrap();
    assert!((r.offset - 2.0).abs() < 0.2, "offset {}", r.offset);
}
