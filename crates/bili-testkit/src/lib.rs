//! Thin blocking adapter over [`wiremock`] so synchronous crates can write
//! offline e2e tests. wiremock binds to `127.0.0.1` on a random port, so tests
//! never reach real Bilibili endpoints. Only the sequencing/recording helpers
//! below are custom; serving and matching are all wiremock.
use std::collections::HashMap;
use wiremock::matchers::{method as m_method, path as m_path};
use wiremock::{Mock, ResponseTemplate};

#[derive(Clone)]
pub struct MockResponse(ResponseTemplate);

impl MockResponse {
    pub fn json(body: impl ToString) -> Self {
        Self(ResponseTemplate::new(200).set_body_raw(body.to_string(), "application/json"))
    }
    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self(ResponseTemplate::new(status).set_body_raw(body.into(), "text/html; charset=utf-8"))
    }
    /// Returns a raw binary response with the given content type.
    pub fn bytes(content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self(ResponseTemplate::new(200).set_body_raw(body.into(), content_type))
    }
    pub fn status(status: u16) -> Self {
        Self(ResponseTemplate::new(status))
    }
    pub fn header(self, k: &str, v: &str) -> Self {
        Self(self.0.append_header(k, v))
    }
}

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

impl RecordedRequest {
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .get(&k.to_ascii_lowercase())
            .map(String::as_str)
    }
    pub fn query_param(&self, k: &str) -> Option<String> {
        self.query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(a, _)| *a == k)
            .map(|(_, v)| v.to_string())
    }
}

pub struct MockServer {
    rt: tokio::runtime::Runtime,
    server: wiremock::MockServer,
    url: String,
}

impl MockServer {
    pub fn start() -> Self {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let server = rt.block_on(wiremock::MockServer::start());
        let url = server.uri();
        assert!(
            url.starts_with("http://127.0.0.1:"),
            "mock must be loopback: {url}"
        );
        Self { rt, server, url }
    }

    /// Base URL like `http://127.0.0.1:12345`.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Serve `responses` in order for `METHOD path`; the last one repeats.
    pub fn mock(&self, method: &str, path: &str, responses: Vec<MockResponse>) {
        assert!(!responses.is_empty());
        let n = responses.len();
        for (i, r) in responses.into_iter().enumerate() {
            let mut mock = Mock::given(m_method(method))
                .and(m_path(path))
                .respond_with(r.0)
                .with_priority((i + 1) as u8);
            if i + 1 < n {
                mock = mock.up_to_n_times(1);
            }
            self.rt.block_on(mock.mount(&self.server));
        }
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.rt
            .block_on(self.server.received_requests())
            .unwrap_or_default()
            .into_iter()
            .map(|r| RecordedRequest {
                method: r.method.to_string(),
                path: r.url.path().to_string(),
                query: r.url.query().unwrap_or("").to_string(),
                headers: r
                    .headers
                    .iter()
                    .map(|(k, v)| {
                        (
                            k.as_str().to_ascii_lowercase(),
                            v.to_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect(),
                body: String::from_utf8_lossy(&r.body).into(),
            })
            .collect()
    }
    pub fn requests_to(&self, path: &str) -> Vec<RecordedRequest> {
        self.requests()
            .into_iter()
            .filter(|r| r.path == path)
            .collect()
    }
}
