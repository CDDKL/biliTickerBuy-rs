//! Ports of `test_bili_request_maintenance.py`, `test_bili_request_h2_recovery.py`
//! and the H2 client interface/fan-out tests in `test_local_fanout_proxy_strategy.py`.
use bili_core::net::{
    AbstractH2Client, BiliClient, BiliClientOptions, Endpoints, FanoutH2Client, H2ClientConfig,
    H2ClientFactory, H2Connection, H2ConnectionConfig, H2ConnectionFactory, H2Error, H2Response,
};
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn ok_json_response(body: Value) -> H2Response {
    H2Response {
        status: Some(200),
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.to_string().into_bytes(),
        stream_id: 1,
    }
}

#[test]
fn test_handle_100001_calls_registered_handler() {
    let client = BiliClient::new(Endpoints::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    client.set_100001_handler(Some(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    })));
    assert!(client.handle_100001(100001));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn test_handle_100001_ignores_other_errno() {
    let client = BiliClient::new(Endpoints::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    client.set_100001_handler(Some(Arc::new(move || {
        c.fetch_add(1, Ordering::SeqCst);
    })));
    assert!(!client.handle_100001(0));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[derive(Clone)]
enum FakeAction {
    Ok(Value),
    Err(H2Error),
}

struct FlakyClient {
    actions: Arc<Mutex<VecDeque<FakeAction>>>,
    calls: Arc<AtomicUsize>,
    closed: Arc<AtomicUsize>,
    is_closed: AtomicBool,
}

impl AbstractH2Client for FlakyClient {
    fn replace_headers(&self, _headers: Vec<(String, String)>) {}
    fn set_cookie(&self, _name: &str, _value: &str, _domain: &str) {}
    fn head(&self, _url: &str) -> Result<H2Response, H2Error> {
        Ok(ok_json_response(json!({})))
    }
    fn get(&self, url: &str, _params: Option<&Value>) -> Result<H2Response, H2Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.act(url)
    }
    fn post(
        &self,
        _url: &str,
        _data: Option<&Value>,
        _json: Option<&Value>,
    ) -> Result<H2Response, H2Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.act("")
    }
    fn close(&self) {
        if !self.is_closed.swap(true, Ordering::SeqCst) {
            self.closed.fetch_add(1, Ordering::SeqCst);
        }
    }
}

impl FlakyClient {
    fn act(&self, _url: &str) -> Result<H2Response, H2Error> {
        let mut q = self.actions.lock().unwrap();
        match q.pop_front() {
            Some(FakeAction::Ok(v)) => Ok(ok_json_response(v)),
            Some(FakeAction::Err(e)) => Err(e),
            None => Ok(ok_json_response(json!({"code": 0}))),
        }
    }
}

fn recovery_client(actions_all: Vec<FakeAction>, per_client: usize) -> (BiliClient, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(AtomicUsize::new(0));
    let mut by_client: Vec<VecDeque<FakeAction>> = Vec::new();
    for chunk in actions_all.chunks(per_client.max(1)) {
        by_client.push(chunk.iter().cloned().collect());
    }
    let idx = Arc::new(Mutex::new(0usize));
    let c2 = calls.clone();
    let cl2 = closed.clone();
    let factory: H2ClientFactory = Arc::new(move |_cfg| {
        let mut i = idx.lock().unwrap();
        let actions = by_client.get(*i).cloned().unwrap_or_default();
        *i += 1;
        Ok(Arc::new(FlakyClient {
            actions: Arc::new(Mutex::new(actions)),
            calls: c2.clone(),
            closed: cl2.clone(),
            is_closed: AtomicBool::new(false),
        }) as Arc<dyn AbstractH2Client>)
    });
    let opts = BiliClientOptions {
        h2_client_factory: Some(factory),
        ..Default::default()
    };
    let client = BiliClient::with_options(Endpoints::default(), opts).unwrap();
    (client, calls, closed)
}

#[test]
fn test_request_retries_once_after_h2_local_protocol_error() {
    let (client, calls, closed) = recovery_client(
        vec![
            FakeAction::Err(H2Error::protocol("local protocol error")),
            FakeAction::Ok(json!({"msg": "", "data": {"ok": true}})),
        ],
        1,
    );
    let result = client
        .post_json(
            "https://show.bilibili.com/api/ticket/order/createV2",
            &json!({}),
        )
        .unwrap();
    assert_eq!(result.json().unwrap()["data"]["ok"], true);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(closed.load(Ordering::SeqCst), 1);
}

#[test]
fn test_request_raises_connection_error_after_second_h2_local_protocol_error() {
    let (client, calls, closed) = recovery_client(
        vec![
            FakeAction::Err(H2Error::protocol(
                "Invalid input ConnectionInputs.RECV_WINDOW_UPDATE in state ConnectionState.CLOSED",
            )),
            FakeAction::Err(H2Error::protocol(
                "Invalid input ConnectionInputs.RECV_WINDOW_UPDATE in state ConnectionState.CLOSED",
            )),
        ],
        1,
    );
    let err = client
        .post_json(
            "https://show.bilibili.com/api/ticket/order/createV2",
            &json!({}),
        )
        .unwrap_err();
    assert!(err.to_string().contains("HTTP/2 连接已断开"), "{err}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(closed.load(Ordering::SeqCst), 2);
}

#[test]
fn test_request_raises_connection_error_after_second_read_timeout() {
    let (client, calls, closed) = recovery_client(
        vec![
            FakeAction::Err(H2Error::timeout("The read operation timed out")),
            FakeAction::Err(H2Error::timeout("The read operation timed out")),
        ],
        1,
    );
    let err = client
        .post_json(
            "https://show.bilibili.com/api/ticket/order/prepare?project_id=1",
            &json!({}),
        )
        .unwrap_err();
    assert!(err.to_string().contains("网络请求超时"), "{err}");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(closed.load(Ordering::SeqCst), 2);
}

#[derive(Clone)]
enum Call {
    Head(String),
    Get(String, Option<Value>),
    Post(String, Option<Value>, Option<Value>),
}

struct FakeAbstract {
    cfg: H2ClientConfig,
    headers: Mutex<Vec<(String, String)>>,
    cookies: Mutex<Vec<(String, String, String)>>,
    calls: Mutex<Vec<Call>>,
    closed: AtomicBool,
}

impl AbstractH2Client for FakeAbstract {
    fn replace_headers(&self, headers: Vec<(String, String)>) {
        *self.headers.lock().unwrap() = headers;
    }
    fn set_cookie(&self, name: &str, value: &str, domain: &str) {
        self.cookies
            .lock()
            .unwrap()
            .push((name.into(), value.into(), domain.into()));
    }
    fn head(&self, url: &str) -> Result<H2Response, H2Error> {
        self.calls.lock().unwrap().push(Call::Head(url.into()));
        Ok(ok_json_response(json!({})))
    }
    fn get(&self, url: &str, params: Option<&Value>) -> Result<H2Response, H2Error> {
        self.calls
            .lock()
            .unwrap()
            .push(Call::Get(url.into(), params.cloned()));
        Ok(ok_json_response(json!({"msg": ""})))
    }
    fn post(
        &self,
        url: &str,
        data: Option<&Value>,
        json: Option<&Value>,
    ) -> Result<H2Response, H2Error> {
        self.calls
            .lock()
            .unwrap()
            .push(Call::Post(url.into(), data.cloned(), json.cloned()));
        Ok(ok_json_response(json!({"msg": ""})))
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

fn fake_factory() -> (H2ClientFactory, Arc<Mutex<Vec<Arc<FakeAbstract>>>>) {
    let instances: Arc<Mutex<Vec<Arc<FakeAbstract>>>> = Arc::new(Mutex::new(Vec::new()));
    let ins = instances.clone();
    let factory: H2ClientFactory = Arc::new(move |cfg| {
        let client = Arc::new(FakeAbstract {
            headers: Mutex::new(cfg.headers.clone()),
            cfg,
            cookies: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            closed: AtomicBool::new(false),
        });
        ins.lock().unwrap().push(client.clone());
        Ok(client as Arc<dyn AbstractH2Client>)
    });
    (factory, instances)
}

#[test]
fn test_h2_client_constructor_uses_abstract_client_interface() {
    let (factory, instances) = fake_factory();
    let opts = BiliClientOptions {
        h2_client_factory: Some(factory),
        h2_client_options: bili_core::net::H2ClientOptions {
            proxy_pool: Some(vec!["http://127.0.0.1:8080".into()]),
            ..Default::default()
        },
        ..Default::default()
    };
    let client = BiliClient::with_options(Endpoints::default(), opts).unwrap();
    client.set_cookie_header("SESSDATA=abc");
    let url = "https://show.bilibili.com/api/ticket/order/createV2";

    client.prewarm_h2_connection(url);
    client
        .h2_send("post", url, Some(&json!({"project_id": 1})), true)
        .unwrap();
    client
        .h2_send("get", url, Some(&json!({"project_id": 1})), false)
        .unwrap();

    let fake = instances.lock().unwrap()[0].clone();
    assert!(fake.cfg.http2);
    assert_eq!(
        fake.cfg.proxy_pool,
        Some(vec!["http://127.0.0.1:8080".to_string()])
    );
    let ua = fake
        .headers
        .lock()
        .unwrap()
        .iter()
        .find(|(k, _)| k == "user-agent")
        .unwrap()
        .1
        .clone();
    assert_eq!(ua, client.get_user_agent());
    assert_eq!(
        *fake.cookies.lock().unwrap(),
        vec![
            ("SESSDATA".into(), "abc".into(), ".bilibili.com".into()),
            ("SESSDATA".into(), "abc".into(), ".bilibili.com".into()),
            ("SESSDATA".into(), "abc".into(), ".bilibili.com".into()),
        ]
    );
    let calls = fake.calls.lock().unwrap();
    assert_eq!(calls.len(), 3);
    assert!(matches!(&calls[0], Call::Head(u) if u == url));
    assert!(matches!(&calls[1], Call::Post(u, None, Some(v)) if u == url && v["project_id"] == 1));
    assert!(matches!(&calls[2], Call::Get(u, Some(v)) if u == url && v["project_id"] == 1));
    drop(calls);

    client.invalidate_h2_client();
    assert!(fake.closed.load(Ordering::SeqCst));
}

#[test]
fn test_h2_send_forwards_current_headers_and_resets_stale_values() {
    let (factory, instances) = fake_factory();
    let opts = BiliClientOptions {
        h2_client_factory: Some(factory),
        ..Default::default()
    };
    let client = BiliClient::with_options(Endpoints::default(), opts).unwrap();
    client.set_header("origin", "https://mall.bilibili.com");
    client.set_header(
        "referer",
        "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?id=1003217",
    );
    client.set_header("x-ticket-renovation-test", "1");
    client
        .h2_send(
            "post",
            "https://mall.bilibili.com/mall-search-items/items_detail/info",
            Some(&json!({"itemsId": 1003217, "itemsDetailPageType": 3})),
            true,
        )
        .unwrap();
    let fake = instances.lock().unwrap()[0].clone();
    let headers = fake.headers.lock().unwrap().clone();
    let get = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(
        get("origin").as_deref(),
        Some("https://mall.bilibili.com")
    );
    assert!(get("referer").unwrap().ends_with("?id=1003217"));
    assert_eq!(get("content-type").as_deref(), Some("application/json"));
    assert_eq!(get("x-ticket-renovation-test").as_deref(), Some("1"));

    client.remove_header("origin");
    client.remove_header("referer");
    client.remove_header("x-ticket-renovation-test");
    client
        .h2_send(
            "get",
            "https://show.bilibili.com/api/ticket/project/getV2",
            None,
            false,
        )
        .unwrap();
    let headers = fake.headers.lock().unwrap().clone();
    for gone in ["origin", "referer", "x-ticket-renovation-test", "content-type"] {
        assert!(
            !headers.iter().any(|(k, _)| k == gone),
            "{gone} should be absent: {headers:?}"
        );
    }
}

#[test]
fn test_replace_proxy_pool_updates_h2_client_options() {
    let (factory, instances) = fake_factory();
    let opts = BiliClientOptions {
        proxy: "http://127.0.0.1:18080".into(),
        h2_client_factory: Some(factory),
        h2_client_options: bili_core::net::H2ClientOptions {
            proxy_pool: Some(vec!["http://127.0.0.1:18080".into()]),
            ..Default::default()
        },
        ..Default::default()
    };
    let client = BiliClient::with_options(Endpoints::default(), opts).unwrap();
    client.set_cookie_header("SESSDATA=abc");
    let url = "https://show.bilibili.com/api/ticket/order/createV2";
    client
        .h2_send("post", url, Some(&json!({"project_id": 1})), true)
        .unwrap();
    let first = instances.lock().unwrap()[0].clone();

    client
        .replace_proxy_pool("http://127.0.0.1:28080,http://127.0.0.1:38080")
        .unwrap();
    client
        .h2_send("post", url, Some(&json!({"project_id": 1})), true)
        .unwrap();

    assert!(first.closed.load(Ordering::SeqCst));
    assert_eq!(
        instances.lock().unwrap()[1].cfg.proxy_pool,
        Some(vec![
            "http://127.0.0.1:28080".to_string(),
            "http://127.0.0.1:38080".to_string()
        ])
    );
}

#[derive(Default)]
struct FakeConnState {
    bodies_by_proxy: HashMap<String, VecDeque<Vec<u8>>>,
    errors_by_proxy: HashMap<String, VecDeque<String>>,
    responses_by_proxy: HashMap<String, VecDeque<(u16, Vec<u8>)>>,
}

struct FakeConn {
    proxy_url: Option<String>,
    source_ip: Option<String>,
    calls: Arc<Mutex<Vec<(String, String)>>>,
    closed: Arc<AtomicBool>,
    state: Arc<Mutex<FakeConnState>>,
}

impl FakeConn {
    fn key(&self) -> String {
        self.proxy_url.clone().unwrap_or_default()
    }
}

impl H2Connection for FakeConn {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<H2Response, H2Error> {
        self.calls.lock().unwrap().push(("GET".into(), url.into()));
        Ok(H2Response {
            status: Some(200),
            headers: vec![(":status".into(), "200".into())],
            body: b"ok".to_vec(),
            stream_id: 1,
        })
    }
    fn post(
        &self,
        url: &str,
        _headers: &[(String, String)],
        _content: &[u8],
    ) -> Result<H2Response, H2Error> {
        self.calls.lock().unwrap().push(("POST".into(), url.into()));
        let key = self.key();
        let mut st = self.state.lock().unwrap();
        if let Some(errs) = st.errors_by_proxy.get_mut(&key) {
            if let Some(msg) = errs.pop_front() {
                return Err(H2Error::protocol(msg));
            }
        }
        let (status, body) = if let Some(resps) = st.responses_by_proxy.get_mut(&key) {
            if let Some((s, b)) = resps.pop_front() {
                (s, b)
            } else {
                (200, b"{\"errno\":0}".to_vec())
            }
        } else if let Some(bodies) = st.bodies_by_proxy.get_mut(&key) {
            (200, bodies.pop_front().unwrap_or_else(|| b"{\"errno\":0}".to_vec()))
        } else {
            (200, b"{\"errno\":0}".to_vec())
        };
        Ok(H2Response {
            status: Some(status),
            headers: vec![(":status".into(), status.to_string())],
            body,
            stream_id: 1,
        })
    }
    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }
}

struct FakeConnHarness {
    instances: Arc<Mutex<Vec<(Arc<FakeConn>, Arc<Mutex<Vec<(String, String)>>>)>>>,
    state: Arc<Mutex<FakeConnState>>,
    factory: H2ConnectionFactory,
}

fn conn_harness() -> FakeConnHarness {
    let state = Arc::new(Mutex::new(FakeConnState::default()));
    let instances: Arc<Mutex<Vec<(Arc<FakeConn>, Arc<Mutex<Vec<(String, String)>>>)>>> =
        Arc::new(Mutex::new(Vec::new()));
    let st = state.clone();
    let ins = instances.clone();
    let factory: H2ConnectionFactory = Arc::new(move |cfg: H2ConnectionConfig| {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let conn = Arc::new(FakeConn {
            proxy_url: cfg.proxy_url.clone(),
            source_ip: cfg.source_ip.clone(),
            calls: calls.clone(),
            closed: Arc::new(AtomicBool::new(false)),
            state: st.clone(),
        });
        ins.lock().unwrap().push((conn.clone(), calls));
        Ok(conn as Arc<dyn H2Connection>)
    });
    FakeConnHarness {
        instances,
        state,
        factory,
    }
}

fn make_fanout(proxy_pool: &[&str], per_ip: usize, h: &FakeConnHarness) -> FanoutH2Client {
    let pool: Vec<String> = proxy_pool.iter().map(|s| s.to_string()).collect();
    FanoutH2Client::new(
        Some(&pool),
        None,
        per_ip,
        "https://show.bilibili.com/",
        "show.bilibili.com",
        Duration::from_secs(2),
        h.factory.clone(),
    )
    .unwrap()
}

const CREATE_URL: &str = "https://show.bilibili.com/api/ticket/order/createV2";

#[test]
fn test_proxy_pool_fanout_builds_one_create_connection_per_proxy() {
    let h = conn_harness();
    let client = make_fanout(
        &["http://127.0.0.1:18080", "socks5://127.0.0.1:19090"],
        1,
        &h,
    );
    let response = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.status, Some(200));
    let instances = h.instances.lock().unwrap();
    let mut business: Vec<String> = instances
        .iter()
        .filter(|(_, calls)| {
            calls
                .lock()
                .unwrap()
                .last()
                .map(|(m, u)| m == "POST" && u == CREATE_URL)
                .unwrap_or(false)
        })
        .map(|(conn, _)| conn.proxy_url.clone().unwrap_or_default())
        .collect();
    business.sort();
    assert_eq!(
        business,
        vec![
            "http://127.0.0.1:18080".to_string(),
            "socks5://127.0.0.1:19090".to_string()
        ]
    );
}

#[test]
fn test_proxy_pool_fanout_can_use_direct_single_source() {
    let h = conn_harness();
    let client = make_fanout(&["none"], 2, &h);
    let response = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.status, Some(200));
    let instances = h.instances.lock().unwrap();
    let business: Vec<_> = instances
        .iter()
        .filter(|(_, calls)| {
            calls
                .lock()
                .unwrap()
                .last()
                .map(|(m, u)| m == "POST" && u == CREATE_URL)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(business.len(), 2);
    for (conn, _) in &business {
        assert_eq!(conn.source_ip, None);
        assert_eq!(conn.proxy_url, None);
    }
}

#[test]
fn test_proxy_pool_fanout_detects_percent_encoded_create_v2_path() {
    let h = conn_harness();
    let client = make_fanout(&["none"], 2, &h);
    let encoded = "https://show.bilibili.com/api/%74icket/%6frder/crea%74eV%32";
    let response = client
        .post(encoded, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.status, Some(200));
    let instances = h.instances.lock().unwrap();
    let count = instances
        .iter()
        .filter(|(_, calls)| {
            calls
                .lock()
                .unwrap()
                .last()
                .map(|(_, u)| u == encoded)
                .unwrap_or(false)
        })
        .count();
    assert_eq!(count, 2);
}

#[test]
fn test_proxy_pool_fanout_prefers_success_from_one_round() {
    let h = conn_harness();
    {
        let mut st = h.state.lock().unwrap();
        st.bodies_by_proxy.insert(
            "http://127.0.0.1:18080".into(),
            vec![b"{\"errno\":900001}".to_vec()].into(),
        );
        st.bodies_by_proxy.insert(
            "http://127.0.0.1:28080".into(),
            vec![b"{\"errno\":0}".to_vec()].into(),
        );
    }
    let client = make_fanout(&["http://127.0.0.1:18080", "http://127.0.0.1:28080"], 1, &h);
    let response = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.json().unwrap()["errno"], 0);
    let instances = h.instances.lock().unwrap();
    let posts: usize = instances
        .iter()
        .map(|(_, calls)| {
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, _)| m == "POST")
                .count()
        })
        .sum();
    assert_eq!(posts, 2);
}

#[test]
fn test_proxy_pool_fanout_returns_best_failure_after_one_round() {
    let h = conn_harness();
    {
        let mut st = h.state.lock().unwrap();
        for key in ["http://127.0.0.1:18080", "http://127.0.0.1:28080"] {
            st.bodies_by_proxy.insert(
                key.into(),
                vec![b"{\"errno\":900001}".to_vec(), b"{\"errno\":0}".to_vec()].into(),
            );
        }
    }
    let client = make_fanout(&["http://127.0.0.1:18080", "http://127.0.0.1:28080"], 1, &h);
    let response = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.json().unwrap()["errno"], 900001);
    let st = h.state.lock().unwrap();
    for key in ["http://127.0.0.1:18080", "http://127.0.0.1:28080"] {
        let remaining: Vec<Vec<u8>> = st.bodies_by_proxy[&key.to_string()].iter().cloned().collect();
        assert_eq!(remaining, vec![b"{\"errno\":0}".to_vec()]);
    }
}

#[test]
fn test_proxy_pool_fanout_prefers_900001_before_other_failures() {
    let h = conn_harness();
    {
        let mut st = h.state.lock().unwrap();
        st.responses_by_proxy.insert(
            "http://127.0.0.1:18080".into(),
            vec![(200, b"{\"errno\":900001}".to_vec())].into(),
        );
        st.responses_by_proxy.insert(
            "http://127.0.0.1:28080".into(),
            vec![(500, b"server error".to_vec())].into(),
        );
    }
    let client = make_fanout(&["http://127.0.0.1:18080", "http://127.0.0.1:28080"], 1, &h);
    let response = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap();
    assert_eq!(response.status, Some(200));
    assert_eq!(response.json().unwrap()["errno"], 900001);
}

#[test]
fn test_proxy_pool_fanout_raises_when_all_slots_fail_once() {
    let h = conn_harness();
    {
        let mut st = h.state.lock().unwrap();
        for key in ["http://127.0.0.1:18080", "http://127.0.0.1:28080"] {
            st.errors_by_proxy
                .insert(key.into(), vec!["closed".into()].into());
        }
    }
    let client = make_fanout(&["http://127.0.0.1:18080", "http://127.0.0.1:28080"], 1, &h);
    let err = client
        .post(CREATE_URL, None, Some(&json!({"project_id": 1})))
        .unwrap_err();
    assert!(err.to_string().contains("closed"), "{err}");
    let instances = h.instances.lock().unwrap();
    let posts: usize = instances
        .iter()
        .map(|(_, calls)| {
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(m, _)| m == "POST")
                .count()
        })
        .sum();
    assert_eq!(posts, 2);
}
