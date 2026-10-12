//! Minimal blocking HTTP/1.1 mock server for tests. Binds **only** to
//! `127.0.0.1` on an ephemeral port, so tests never reach real endpoints.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Debug, Clone)]
pub struct MockResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl MockResponse {
    pub fn json(body: impl ToString) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: body.to_string(),
        }
    }
    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())],
            body: body.into(),
        }
    }
    pub fn status(status: u16) -> Self {
        Self::text(status, "")
    }
    pub fn header(mut self, k: &str, v: &str) -> Self {
        self.headers.push((k.into(), v.into()));
        self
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

type Routes = HashMap<(String, String), Vec<MockResponse>>;

pub struct MockServer {
    addr: String,
    routes: Arc<Mutex<Routes>>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

impl MockServer {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1");
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<Routes>> = Default::default();
        let requests: Arc<Mutex<Vec<RecordedRequest>>> = Default::default();
        let (r, q) = (routes.clone(), requests.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (r, q) = (r.clone(), q.clone());
                thread::spawn(move || {
                    let _ = handle(stream, &r, &q);
                });
            }
        });
        Self {
            addr,
            routes,
            requests,
        }
    }

    /// Base URL like `http://127.0.0.1:12345`.
    pub fn url(&self) -> &str {
        &self.addr
    }

    /// Register a sequence of responses for `METHOD path`. Responses are served
    /// in order; the last one repeats forever.
    pub fn mock(&self, method: &str, path: &str, responses: Vec<MockResponse>) {
        assert!(!responses.is_empty());
        self.routes
            .lock()
            .unwrap()
            .insert((method.to_uppercase(), path.to_string()), responses);
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().unwrap().clone()
    }
    pub fn requests_to(&self, path: &str) -> Vec<RecordedRequest> {
        self.requests()
            .into_iter()
            .filter(|r| r.path == path)
            .collect()
    }
}

fn handle(
    stream: TcpStream,
    routes: &Mutex<Routes>,
    reqs: &Mutex<Vec<RecordedRequest>>,
) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };
    let mut headers = HashMap::new();
    loop {
        let mut h = String::new();
        if reader.read_line(&mut h)? == 0 || h == "\r\n" || h == "\n" {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    reqs.lock().unwrap().push(RecordedRequest {
        method: method.clone(),
        path: path.clone(),
        query,
        headers,
        body: String::from_utf8_lossy(&body).into(),
    });
    let resp = {
        let mut r = routes.lock().unwrap();
        match r.get_mut(&(method, path)) {
            Some(q) if q.len() > 1 => q.remove(0),
            Some(q) => q[0].clone(),
            None => MockResponse::text(404, "no mock"),
        }
    };
    let mut out = stream;
    let mut head = format!(
        "HTTP/1.1 {} MOCK\r\nContent-Length: {}\r\nConnection: close\r\n",
        resp.status,
        resp.body.len()
    );
    for (k, v) in &resp.headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    out.write_all(head.as_bytes())?;
    out.write_all(resp.body.as_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn serves_sequence_and_records() {
        let s = MockServer::start();
        assert!(s.url().starts_with("http://127.0.0.1:"));
        s.mock(
            "GET",
            "/a",
            vec![MockResponse::json("1"), MockResponse::json("2")],
        );
        let get = |p: &str| {
            let mut c = TcpStream::connect(s.url().trim_start_matches("http://")).unwrap();
            write!(c, "GET {p} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut o = String::new();
            c.read_to_string(&mut o).unwrap();
            o
        };
        assert!(get("/a?x=1").ends_with("1"));
        assert!(get("/a").ends_with("2"));
        assert!(get("/a").ends_with("2"));
        assert!(get("/nope").starts_with("HTTP/1.1 404"));
        assert_eq!(
            s.requests_to("/a")[0].query_param("x").as_deref(),
            Some("1")
        );
    }
}
