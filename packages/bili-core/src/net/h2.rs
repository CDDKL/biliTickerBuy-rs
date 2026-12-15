//! HTTP client abstraction shared by `BiliRequest` and the proxy fan-out client.
//!
//! The default implementation is a blocking `ureq` adapter (HTTP/1.1 or HTTP/2
//! negotiated by the server). `FanoutH2Client` mirrors Python's
//! `ProxyPoolCreateV2FanoutJA3H2Client`: every proxy/source opens its own
//! connection and `createV2` requests are broadcast to the whole pool.
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use url::Url;

/// Error category used by `BiliClient` to decide whether to rebuild a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H2ErrorKind {
    /// Request or connect timed out.
    Timeout,
    /// Local connection/protocol failure (connection closed, reset, protocol error).
    LocalProtocol,
    /// Connection-level failure that should not trigger a retry.
    Connect,
}

/// Error returned by the H2 client abstraction.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct H2Error {
    pub kind: H2ErrorKind,
    pub message: String,
}

impl H2Error {
    /// Builds a timeout error.
    pub fn timeout(message: impl Into<String>) -> Self {
        Self {
            kind: H2ErrorKind::Timeout,
            message: message.into(),
        }
    }
    /// Builds a local protocol/connection error.
    pub fn protocol(message: impl Into<String>) -> Self {
        Self {
            kind: H2ErrorKind::LocalProtocol,
            message: message.into(),
        }
    }
    /// Builds a non-retryable connection error.
    pub fn connect(message: impl Into<String>) -> Self {
        Self {
            kind: H2ErrorKind::Connect,
            message: message.into(),
        }
    }
    /// Returns whether the error is a timeout.
    pub fn is_timeout(&self) -> bool {
        self.kind == H2ErrorKind::Timeout
    }
    /// Returns whether the error should trigger an H2 client rebuild + retry.
    pub fn is_local_protocol(&self) -> bool {
        self.kind == H2ErrorKind::LocalProtocol
    }
}

/// Response returned by the H2 abstraction.
#[derive(Debug, Clone)]
pub struct H2Response {
    pub status: Option<u16>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub stream_id: u32,
}

impl H2Response {
    /// Decodes the body as UTF-8 with replacement characters.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
    /// Parses the response body as JSON.
    pub fn json(&self) -> Result<Value, String> {
        serde_json::from_slice(&self.body).map_err(|e| e.to_string())
    }
}

/// Configuration passed to an H2 client factory.
#[derive(Debug, Clone)]
pub struct H2ClientConfig {
    pub http2: bool,
    pub proxy: Option<String>,
    pub proxy_pool: Option<Vec<String>>,
    pub connections_per_source_ip: usize,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub headers: Vec<(String, String)>,
    pub cookies: Vec<(String, String)>,
    pub healthcheck_url: String,
    pub healthcheck_host: String,
}

/// Factory producing an H2 client (the default is the `ureq` adapter).
pub type H2ClientFactory =
    Arc<dyn Fn(H2ClientConfig) -> Result<Arc<dyn AbstractH2Client>, H2Error> + Send + Sync>;

/// Minimal abstract client required by `BiliClient`.
pub trait AbstractH2Client: Send + Sync {
    /// Replaces the request headers sent with every request.
    fn replace_headers(&self, headers: Vec<(String, String)>);
    /// Adds/updates a cookie sent on requests.
    fn set_cookie(&self, name: &str, value: &str, domain: &str);
    /// Sends a HEAD request.
    fn head(&self, url: &str) -> Result<H2Response, H2Error>;
    /// Sends a GET request, optionally appending query parameters.
    fn get(&self, url: &str, params: Option<&Value>) -> Result<H2Response, H2Error>;
    /// Sends a POST request with either form data or a JSON body.
    fn post(
        &self,
        url: &str,
        data: Option<&Value>,
        json: Option<&Value>,
    ) -> Result<H2Response, H2Error>;
    /// Closes underlying connections.
    fn close(&self);
}

/// Default blocking `ureq` adapter used when no custom H2 client is injected.
pub struct UreqH2Client {
    agent: ureq::Agent,
    headers: RwLock<Vec<(String, String)>>,
    cookies: RwLock<Vec<(String, String)>>,
}

impl UreqH2Client {
    /// Builds an adapter from client configuration (proxy + timeouts).
    pub fn new(config: H2ClientConfig) -> Result<Self, H2Error> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(config.connect_timeout)
            .timeout_read(config.read_timeout)
            .redirects(0);
        if let Some(proxy) = config.proxy.as_deref() {
            let proxy = proxy.trim();
            if !proxy.is_empty() && !proxy.eq_ignore_ascii_case("none") {
                let p = ureq::Proxy::new(proxy).map_err(|e| H2Error::connect(e.to_string()))?;
                builder = builder.proxy(p);
            }
        }
        let agent = builder.build();
        let headers = config.headers;
        let mut cookie_list: Vec<(String, String)> = Vec::new();
        for (name, value) in config.cookies {
            if let Some(existing) = cookie_list.iter_mut().find(|(k, _)| k == &name) {
                existing.1 = value;
            } else {
                cookie_list.push((name, value));
            }
        }
        Ok(Self {
            agent,
            headers: RwLock::new(headers),
            cookies: RwLock::new(cookie_list),
        })
    }

    /// Builds a `ureq::Request` with stored headers and cookies applied.
    fn request(&self, method: &str, url: &str) -> ureq::Request {
        let mut req = self.agent.request(method, url);
        let mut has_cookie = false;
        for (name, value) in self.headers.read().unwrap().iter() {
            if name.eq_ignore_ascii_case("cookie") {
                has_cookie = true;
            }
            req = req.set(name, value);
        }
        if !has_cookie {
            let cookies = self.cookies.read().unwrap();
            if !cookies.is_empty() {
                let joined = cookies
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                req = req.set("cookie", &joined);
            }
        }
        req
    }

    /// Converts a `ureq` result into an `H2Response`.
    fn finish(res: Result<ureq::Response, ureq::Error>) -> Result<H2Response, H2Error> {
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(t)) => {
                let msg = t.to_string();
                let lower = msg.to_lowercase();
                if lower.contains("timed out") || lower.contains("timeout") {
                    return Err(H2Error::timeout(msg));
                }
                return Err(H2Error::connect(msg));
            }
        };
        let status = resp.status();
        let mut headers = Vec::new();
        let mut names = resp.headers_names();
        names.dedup();
        for name in names {
            for v in resp.all(&name) {
                headers.push((name.clone(), v.to_string()));
            }
        }
        let body = resp
            .into_string()
            .map_err(|e| H2Error::connect(e.to_string()))?
            .into_bytes();
        Ok(H2Response {
            status: Some(status),
            headers,
            body,
            stream_id: 0,
        })
    }

    /// Appends object query parameters to a URL.
    fn append_params(url: &str, params: Option<&Value>) -> String {
        let Some(params) = params else {
            return url.to_string();
        };
        let encoded = match params {
            Value::Object(map) => map
                .iter()
                .map(|(k, v)| {
                    let val = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    format!(
                        "{}={}",
                        percent_encoding::utf8_percent_encode(
                            k,
                            percent_encoding::NON_ALPHANUMERIC
                        ),
                        percent_encoding::utf8_percent_encode(
                            &val,
                            percent_encoding::NON_ALPHANUMERIC
                        )
                    )
                })
                .collect::<Vec<_>>()
                .join("&"),
            Value::String(s) => s.clone(),
            _ => String::new(),
        };
        if encoded.is_empty() {
            return url.to_string();
        }
        if url.contains('?') {
            format!("{url}&{encoded}")
        } else {
            format!("{url}?{encoded}")
        }
    }

    /// Encodes form data into `application/x-www-form-urlencoded` body text.
    fn form_body(data: Option<&Value>) -> String {
        let Some(data) = data else {
            return String::new();
        };
        match data {
            Value::Object(map) => map
                .iter()
                .map(|(k, v)| {
                    let val = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        other => other.to_string(),
                    };
                    format!(
                        "{}={}",
                        percent_encoding::utf8_percent_encode(
                            k,
                            percent_encoding::NON_ALPHANUMERIC
                        ),
                        percent_encoding::utf8_percent_encode(
                            &val,
                            percent_encoding::NON_ALPHANUMERIC
                        )
                    )
                })
                .collect::<Vec<_>>()
                .join("&"),
            Value::String(s) => s.clone(),
            _ => String::new(),
        }
    }
}

impl AbstractH2Client for UreqH2Client {
    /// Replaces the stored header list.
    fn replace_headers(&self, headers: Vec<(String, String)>) {
        *self.headers.write().unwrap() = headers;
    }
    /// Stores a cookie value by name.
    fn set_cookie(&self, name: &str, value: &str, _domain: &str) {
        let mut cookies = self.cookies.write().unwrap();
        if let Some(existing) = cookies.iter_mut().find(|(k, _)| k == name) {
            existing.1 = value.to_string();
        } else {
            cookies.push((name.to_string(), value.to_string()));
        }
    }
    /// Sends a HEAD request through `ureq`.
    fn head(&self, url: &str) -> Result<H2Response, H2Error> {
        Self::finish(self.request("HEAD", url).call())
    }
    /// Sends a GET request with optional query parameters.
    fn get(&self, url: &str, params: Option<&Value>) -> Result<H2Response, H2Error> {
        let url = Self::append_params(url, params);
        Self::finish(self.request("GET", &url).call())
    }
    /// Sends a POST with either a JSON body or form-encoded data.
    fn post(
        &self,
        url: &str,
        data: Option<&Value>,
        json: Option<&Value>,
    ) -> Result<H2Response, H2Error> {
        let body = if let Some(j) = json {
            j.to_string()
        } else {
            Self::form_body(data)
        };
        Self::finish(self.request("POST", url).send_string(&body))
    }
    /// Dropping the adapter closes its pooled connections.
    fn close(&self) {}
}

/// Parsed proxy connection details.
struct ProxyInfo {
    scheme: String,
    host: String,
    port: u16,
    auth: Option<(String, String)>,
}

/// Parses a proxy URL into scheme/host/port and optional embedded credentials.
fn parse_proxy_url(proxy: &str) -> Result<ProxyInfo, String> {
    let parsed = Url::parse(proxy).map_err(|e| format!("invalid proxy url: {e}"))?;
    let host = parsed.host_str().ok_or("proxy url missing host")?.to_string();
    let port = parsed.port().unwrap_or(1080);
    let auth = if !parsed.username().is_empty() {
        Some((
            parsed.username().to_string(),
            parsed.password().unwrap_or("").to_string(),
        ))
    } else {
        None
    };
    Ok(ProxyInfo {
        scheme: parsed.scheme().to_string(),
        host,
        port,
        auth,
    })
}

/// Minimal adapter for connecting through an HTTP CONNECT or SOCKS5 proxy.
///
/// This helper is only used by the real H2 transport; tests inject a fake
/// `H2Connection` factory instead.
pub(crate) mod transport {
    use super::*;
    use bytes::Bytes;
    use h2::client;
    use std::collections::VecDeque;
    use std::io;
    use std::pin::Pin;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::task::{Context, Poll};
    use std::time::Duration;
    use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
    use tokio::net::TcpStream;

    /// Connection parameters for one HTTP/2 connection.
    #[derive(Debug, Clone)]
    pub struct H2ConnectionConfig {
        pub remote_host: String,
        pub source_ip: Option<String>,
        pub port: u16,
        pub sni: Option<String>,
        pub family: String,
        pub timeout: Duration,
        pub proxy_url: Option<String>,
        pub assert_ja: bool,
    }

    /// HTTP/2 connection interface used by the fan-out client.
    pub trait H2Connection: Send + Sync {
        /// Sends a GET request on this connection.
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<H2Response, H2Error>;
        /// Sends a POST request on this connection.
        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            content: &[u8],
        ) -> Result<H2Response, H2Error>;
        /// Closes the connection.
        fn close(&self);
    }

    /// Factory creating an H2 connection for a source.
    pub type H2ConnectionFactory =
        Arc<dyn Fn(H2ConnectionConfig) -> Result<Arc<dyn H2Connection>, H2Error> + Send + Sync>;

    enum Command {
        Get {
            url: String,
            headers: Vec<(String, String)>,
            reply: Sender<Result<H2Response, H2Error>>,
        },
        Post {
            url: String,
            headers: Vec<(String, String)>,
            content: Vec<u8>,
            reply: Sender<Result<H2Response, H2Error>>,
        },
        Close,
    }

    /// Real JA3-camouflaged TLS 1.3 + h2 connection backed by a dedicated worker thread.
    pub struct DefaultH2Connection {
        tx: Mutex<Option<Sender<Command>>>,
        join: Mutex<Option<std::thread::JoinHandle<()>>>,
    }

    impl DefaultH2Connection {
        /// Starts a worker thread and waits for the initial HTTP/2 handshake.
        pub fn connect(cfg: H2ConnectionConfig) -> Result<Arc<Self>, H2Error> {
            let (init_tx, init_rx) = mpsc::channel::<Result<(), H2Error>>();
            let (cmd_tx, cmd_rx) = mpsc::channel::<Command>();
            let worker_cfg = cfg.clone();
            let join = std::thread::Builder::new()
                .name("btb-h2-worker".into())
                .spawn(move || worker_main(worker_cfg, cmd_rx, init_tx))
                .map_err(|e| H2Error::connect(e.to_string()))?;
            match init_rx.recv() {
                Ok(Ok(())) => Ok(Arc::new(Self {
                    tx: Mutex::new(Some(cmd_tx)),
                    join: Mutex::new(Some(join)),
                })),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(H2Error::connect(e.to_string())),
            }
        }

        /// Sends a command to the worker and waits for the response.
        fn call(&self, build: impl FnOnce(Sender<Result<H2Response, H2Error>>) -> Command) -> Result<H2Response, H2Error> {
            let (reply_tx, reply_rx) = mpsc::channel();
            let tx = self
                .tx
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| H2Error::protocol("HTTP/2 connection closed"))?;
            tx.send(build(reply_tx))
                .map_err(|e| H2Error::protocol(e.to_string()))?;
            reply_rx
                .recv()
                .map_err(|e| H2Error::protocol(e.to_string()))?
        }
    }

    impl H2Connection for DefaultH2Connection {
        /// Sends a GET request through the worker thread.
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<H2Response, H2Error> {
            let url = url.to_string();
            let headers = headers.to_vec();
            self.call(|reply| Command::Get {
                url,
                headers,
                reply,
            })
        }
        /// Sends a POST request through the worker thread.
        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            content: &[u8],
        ) -> Result<H2Response, H2Error> {
            let url = url.to_string();
            let headers = headers.to_vec();
            let content = content.to_vec();
            self.call(|reply| Command::Post {
                url,
                headers,
                content,
                reply,
            })
        }
        /// Tells the worker to close the connection and stops it.
        fn close(&self) {
            if let Some(tx) = self.tx.lock().unwrap().take() {
                let _ = tx.send(Command::Close);
            }
            if let Some(join) = self.join.lock().unwrap().take() {
                let _ = join.join();
            }
        }
    }

    impl Drop for DefaultH2Connection {
        /// Ensures the background worker is closed when the connection is dropped.
        fn drop(&mut self) {
            self.close();
        }
    }

    /// Async TLS 1.3 record stream over a socket whose handshake used the JA3 ClientHello.
    struct Ja3TlsStream {
        tcp: TcpStream,
        read_cipher: crate::net::ja3::TrafficCipher,
        write_cipher: crate::net::ja3::TrafficCipher,
        read_raw: Vec<u8>,
        plain_buf: VecDeque<u8>,
        write_buf: Vec<u8>,
        write_pos: usize,
        eof: bool,
    }

    impl Ja3TlsStream {
        /// Creates the stream from the post-handshake application traffic ciphers.
        fn new(
            tcp: TcpStream,
            read_cipher: crate::net::ja3::TrafficCipher,
            write_cipher: crate::net::ja3::TrafficCipher,
        ) -> Self {
            Self {
                tcp,
                read_cipher,
                write_cipher,
                read_raw: Vec::new(),
                plain_buf: VecDeque::new(),
                write_buf: Vec::new(),
                write_pos: 0,
                eof: false,
            }
        }

        /// Flushes queued TLS records to the TCP socket.
        fn flush_write(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            while self.write_pos < self.write_buf.len() {
                match Pin::new(&mut self.tcp).poll_write(cx, &self.write_buf[self.write_pos..]) {
                    Poll::Ready(Ok(0)) => {
                        return Poll::Ready(Err(io::Error::new(
                            io::ErrorKind::WriteZero,
                            "failed to write TLS record",
                        )))
                    }
                    Poll::Ready(Ok(n)) => self.write_pos += n,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
            self.write_buf.clear();
            self.write_pos = 0;
            Poll::Ready(Ok(()))
        }

        /// Decrypts every complete buffered TLS record and queues plaintext.
        fn drain_records(&mut self) -> Result<usize, String> {
            let mut appended = 0usize;
            loop {
                if self.read_raw.len() < 5 {
                    break;
                }
                let content_type = self.read_raw[0];
                let length = u16::from_be_bytes([self.read_raw[3], self.read_raw[4]]) as usize;
                if self.read_raw.len() < 5 + length {
                    break;
                }
                let header = [
                    self.read_raw[0],
                    self.read_raw[1],
                    self.read_raw[2],
                    self.read_raw[3],
                    self.read_raw[4],
                ];
                let fragment = self.read_raw[5..5 + length].to_vec();
                self.read_raw.drain(..5 + length);
                match content_type {
                    20 => continue,
                    21 => return Err("TLS alert from server".into()),
                    22 => continue,
                    23 => {
                        let (inner_type, plaintext) =
                            self.read_cipher.decrypt_record(&header, &fragment)?;
                        match inner_type {
                            22 => continue,
                            21 => return Err("TLS alert from server".into()),
                            23 => {
                                if !plaintext.is_empty() {
                                    appended += plaintext.len();
                                    self.plain_buf.extend(plaintext);
                                }
                            }
                            other => {
                                return Err(format!(
                                    "unexpected TLS inner content type {other}"
                                ))
                            }
                        }
                    }
                    other => {
                        return Err(format!("unexpected TLS record content type {other}"))
                    }
                }
            }
            Ok(appended)
        }
    }

    impl AsyncRead for Ja3TlsStream {
        /// Polls plaintext bytes decrypted from TLS records.
        fn poll_read(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            loop {
                if !this.plain_buf.is_empty() {
                    let n = buf.remaining().min(this.plain_buf.len());
                    let mut chunk = Vec::with_capacity(n);
                    for _ in 0..n {
                        chunk.push(this.plain_buf.pop_front().unwrap());
                    }
                    buf.put_slice(&chunk);
                    return Poll::Ready(Ok(()));
                }
                if this.eof {
                    return Poll::Ready(Ok(()));
                }
                if let Err(e) = this.drain_records() {
                    return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, e)));
                }
                if !this.plain_buf.is_empty() {
                    continue;
                }
                let mut tmp = [0u8; 16 * 1024];
                let mut read_buf = ReadBuf::new(&mut tmp);
                match Pin::new(&mut this.tcp).poll_read(cx, &mut read_buf) {
                    Poll::Ready(Ok(())) => {
                        let filled = read_buf.filled();
                        if filled.is_empty() {
                            this.eof = true;
                            return Poll::Ready(Ok(()));
                        }
                        this.read_raw.extend_from_slice(filled);
                    }
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Pending => return Poll::Pending,
                }
            }
        }
    }

    impl AsyncWrite for Ja3TlsStream {
        /// Encrypts and queues plaintext bytes into TLS application data records.
        fn poll_write(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            let this = self.get_mut();
            if buf.is_empty() {
                return Poll::Ready(Ok(0));
            }
            match this.flush_write(cx) {
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
            let chunk_len = buf.len().min(16 * 1024);
            let record = match this.write_cipher.encrypt_record(23, &buf[..chunk_len]) {
                Ok(record) => record,
                Err(e) => return Poll::Ready(Err(io::Error::new(io::ErrorKind::InvalidData, e))),
            };
            this.write_buf = record;
            this.write_pos = 0;
            match this.flush_write(cx) {
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => {}
            }
            Poll::Ready(Ok(chunk_len))
        }

        /// Flushes queued TLS records.
        fn poll_flush(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<io::Result<()>> {
            self.get_mut().flush_write(cx)
        }

        /// Flushes queued records and shuts down the TCP socket.
        fn poll_shutdown(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            match this.flush_write(cx) {
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Pending => return Poll::Pending,
            }
            Pin::new(&mut this.tcp).poll_shutdown(cx)
        }
    }

    /// Resolves the destination and connects a TCP stream, optionally via proxy.
    async fn connect_tcp(cfg: &H2ConnectionConfig) -> Result<TcpStream, H2Error> {
        let proxy_info = match cfg.proxy_url.as_deref() {
            Some(url) if !url.trim().is_empty() && !url.eq_ignore_ascii_case("none") => {
                Some(parse_proxy_url(url).map_err(H2Error::connect)?)
            }
            _ => None,
        };
        let (connect_host, connect_port) = match &proxy_info {
            Some(p) => (p.host.clone(), p.port),
            None => (cfg.remote_host.clone(), cfg.port),
        };
        let mut stream = tokio::time::timeout(cfg.timeout, async {
            let addrs = tokio::net::lookup_host((connect_host.as_str(), connect_port))
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            let mut last_err = None;
            let source_ip = cfg
                .source_ip
                .as_deref()
                .filter(|s| s.parse::<std::net::IpAddr>().is_ok());
            for addr in addrs {
                if let Some(ip) = source_ip {
                    let bind_ip: std::net::IpAddr = ip.parse().unwrap();
                    if bind_ip.is_ipv4() != addr.is_ipv4() {
                        continue;
                    }
                    let sock = if addr.is_ipv4() {
                        tokio::net::TcpSocket::new_v4()
                    } else {
                        tokio::net::TcpSocket::new_v6()
                    }
                    .map_err(|e| H2Error::connect(e.to_string()))?;
                    sock.bind(std::net::SocketAddr::new(bind_ip, 0))
                        .map_err(|e| H2Error::connect(e.to_string()))?;
                    match sock.connect(addr).await {
                        Ok(s) => return Ok(s),
                        Err(e) => last_err = Some(e.to_string()),
                    }
                } else {
                    match TcpStream::connect(addr).await {
                        Ok(s) => return Ok(s),
                        Err(e) => last_err = Some(e.to_string()),
                    }
                }
            }
            Err(H2Error::connect(
                last_err.unwrap_or_else(|| "no address resolved".into()),
            ))
        })
        .await
        .map_err(|_| H2Error::timeout("TCP connect timed out"))??;
        if let Some(proxy) = proxy_info {
            if proxy.scheme.starts_with("socks5") {
                socks5_handshake(
                    &mut stream,
                    &cfg.remote_host,
                    cfg.port,
                    proxy.auth.as_ref(),
                    cfg.timeout,
                )
                .await?;
            } else {
                http_connect_handshake(
                    &mut stream,
                    &cfg.remote_host,
                    cfg.port,
                    proxy.auth.as_ref(),
                    cfg.timeout,
                )
                .await?;
            }
        }
        Ok(stream)
    }

    /// Performs an HTTP CONNECT proxy tunnel handshake on the stream.
    async fn http_connect_handshake(
        stream: &mut TcpStream,
        host: &str,
        port: u16,
        auth: Option<&(String, String)>,
        timeout: Duration,
    ) -> Result<(), H2Error> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut req = format!(
            "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\nProxy-Connection: keep-alive\r\n"
        );
        if let Some((user, pass)) = auth {
            let token = base64_encode(format!("{user}:{pass}").as_bytes());
            req.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
        }
        req.push_str("\r\n");
        let fut = async {
            stream
                .write_all(req.as_bytes())
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            let mut buf = vec![0u8; 4096];
            let mut filled = 0usize;
            loop {
                let n = stream
                    .read(&mut buf[filled..])
                    .await
                    .map_err(|e| H2Error::connect(e.to_string()))?;
                if n == 0 {
                    return Err(H2Error::connect("proxy closed during CONNECT"));
                }
                filled += n;
                if buf[..filled].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
                if filled == buf.len() {
                    return Err(H2Error::connect("proxy response too large"));
                }
            }
            let text = String::from_utf8_lossy(&buf[..filled]);
            if !text.starts_with("HTTP/1.1 200") && !text.starts_with("HTTP/1.0 200") {
                return Err(H2Error::connect(format!("proxy CONNECT failed: {text}")));
            }
            Ok(())
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| H2Error::timeout("proxy CONNECT timed out"))?
    }

    /// Performs a SOCKS5 handshake and CONNECT command on the stream.
    async fn socks5_handshake(
        stream: &mut TcpStream,
        host: &str,
        port: u16,
        auth: Option<&(String, String)>,
        timeout: Duration,
    ) -> Result<(), H2Error> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let fut = async {
            if auth.is_some() {
                stream
                    .write_all(&[5, 2, 0, 2])
                    .await
                    .map_err(|e| H2Error::connect(e.to_string()))?;
            } else {
                stream
                    .write_all(&[5, 1, 0])
                    .await
                    .map_err(|e| H2Error::connect(e.to_string()))?;
            }
            let mut resp = [0u8; 2];
            stream
                .read_exact(&mut resp)
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            if resp[0] != 5 {
                return Err(H2Error::connect("invalid SOCKS5 proxy response"));
            }
            if resp[1] == 2 {
                let (user, pass) = auth.ok_or_else(|| H2Error::connect("SOCKS5 auth required"))?;
                let mut req = vec![1u8, user.len() as u8];
                req.extend_from_slice(user.as_bytes());
                req.push(pass.len() as u8);
                req.extend_from_slice(pass.as_bytes());
                stream
                    .write_all(&req)
                    .await
                    .map_err(|e| H2Error::connect(e.to_string()))?;
                let mut ar = [0u8; 2];
                stream
                    .read_exact(&mut ar)
                    .await
                    .map_err(|e| H2Error::connect(e.to_string()))?;
                if ar[1] != 0 {
                    return Err(H2Error::connect("SOCKS5 authentication failed"));
                }
            } else if resp[1] != 0 {
                return Err(H2Error::connect("SOCKS5 no acceptable method"));
            }
            let mut req = vec![5u8, 1, 0];
            if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
                req.push(1);
                req.extend_from_slice(&ip.octets());
            } else if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
                req.push(4);
                req.extend_from_slice(&ip.octets());
            } else {
                req.push(3);
                req.push(host.len().min(255) as u8);
                req.extend_from_slice(&host.as_bytes()[..host.len().min(255)]);
            }
            req.extend_from_slice(&port.to_be_bytes());
            stream
                .write_all(&req)
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            let mut head = [0u8; 4];
            stream
                .read_exact(&mut head)
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            if head[1] != 0 {
                return Err(H2Error::connect(format!(
                    "SOCKS5 connect failed: code {}",
                    head[1]
                )));
            }
            let addr_len = match head[3] {
                1 => 4,
                4 => 16,
                3 => {
                    let mut l = [0u8; 1];
                    stream
                        .read_exact(&mut l)
                        .await
                        .map_err(|e| H2Error::connect(e.to_string()))?;
                    l[0] as usize
                }
                _ => return Err(H2Error::connect("invalid SOCKS5 address type")),
            };
            let mut skip = vec![0u8; addr_len + 2];
            stream
                .read_exact(&mut skip)
                .await
                .map_err(|e| H2Error::connect(e.to_string()))?;
            Ok(())
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| H2Error::timeout("SOCKS5 handshake timed out"))?
    }

    /// Minimal base64 encoder for proxy Basic auth.
    fn base64_encode(input: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in input.chunks(3) {
            let b = [
                chunk[0],
                chunk.get(1).copied().unwrap_or(0),
                chunk.get(2).copied().unwrap_or(0),
            ];
            let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
            out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
            out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[((n >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[(n & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    /// Connects TCP, performs the JA3-camouflaged TLS 1.3 + h2 handshake, and returns the client handle.
    async fn connect_h2(
        cfg: &H2ConnectionConfig,
    ) -> Result<(client::SendRequest<Bytes>, tokio::task::JoinHandle<()>), H2Error> {
        let tcp = connect_tcp(cfg).await?;
        let sni_host = cfg.sni.clone().unwrap_or_else(|| cfg.remote_host.clone());
        let profile = crate::net::ja3::ClientHelloProfile::default();
        if cfg.assert_ja {
            crate::net::ja3::assert_client_hello_ja(&sni_host, &profile)
                .map_err(H2Error::connect)?;
        }
        let std_tcp = tcp
            .into_std()
            .map_err(|e| H2Error::connect(e.to_string()))?;
        std_tcp
            .set_nonblocking(false)
            .map_err(|e| H2Error::connect(e.to_string()))?;
        let _ = std_tcp.set_read_timeout(Some(cfg.timeout));
        let _ = std_tcp.set_write_timeout(Some(cfg.timeout));
        let session = crate::net::ja3::handshake_sync(std_tcp, &sni_host, &profile).map_err(|e| {
            let lower = e.to_lowercase();
            if lower.contains("timed out") || lower.contains("would block") {
                H2Error::timeout(e)
            } else {
                H2Error::connect(e)
            }
        })?;
        if session.selected_alpn != "h2" {
            return Err(H2Error::connect(format!(
                "server selected ALPN {:?}, expected 'h2'",
                session.selected_alpn
            )));
        }
        let std_tcp = session.tcp;
        std_tcp
            .set_nonblocking(true)
            .map_err(|e| H2Error::connect(e.to_string()))?;
        let tokio_tcp =
            TcpStream::from_std(std_tcp).map_err(|e| H2Error::connect(e.to_string()))?;
        let tls = Ja3TlsStream::new(tokio_tcp, session.server_cipher, session.client_cipher);
        let (send_req, connection) =
            tokio::time::timeout(cfg.timeout, h2::client::handshake(tls))
                .await
                .map_err(|_| H2Error::timeout("HTTP/2 handshake timed out"))?
                .map_err(|e| H2Error::protocol(e.to_string()))?;
        let handle = tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok((send_req, handle))
    }

    /// Sends one HTTP/2 request and collects headers/body.
    async fn send_h2_request(
        send_req: &mut client::SendRequest<Bytes>,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        content: &[u8],
        timeout: Duration,
    ) -> Result<H2Response, H2Error> {
        let parsed = Url::parse(url).map_err(|e| H2Error::connect(e.to_string()))?;
        let mut builder = http::Request::builder().method(method).uri(url);
        for (name, value) in headers {
            let lower = name.to_ascii_lowercase();
            if lower.starts_with(':')
                || matches!(
                    lower.as_str(),
                    "connection"
                        | "host"
                        | "keep-alive"
                        | "proxy-connection"
                        | "te"
                        | "trailer"
                        | "transfer-encoding"
                        | "upgrade"
                        | "content-length"
                )
            {
                continue;
            }
            builder = builder.header(lower.as_str(), value.as_str());
        }
        if method.eq_ignore_ascii_case("POST") {
            builder = builder.header("content-length", content.len().to_string());
        }
        let request = builder
            .body(())
            .map_err(|e| H2Error::protocol(e.to_string()))?;
        let fut = async {
            let (response_fut, mut stream) = send_req
                .send_request(request, content.is_empty())
                .map_err(|e| H2Error::protocol(e.to_string()))?;
            if !content.is_empty() {
                stream
                    .send_data(Bytes::copy_from_slice(content), true)
                    .map_err(|e| H2Error::protocol(e.to_string()))?;
            }
            let response = response_fut
                .await
                .map_err(|e| H2Error::protocol(e.to_string()))?;
            let status = Some(response.status().as_u16());
            let mut response_headers = Vec::new();
            for (name, value) in response.headers() {
                response_headers.push((
                    name.as_str().to_string(),
                    value.to_str().unwrap_or("").to_string(),
                ));
            }
            let mut body = response.into_body();
            let mut out = Vec::new();
            while let Some(chunk) = body.data().await {
                let chunk = chunk.map_err(|e| H2Error::protocol(e.to_string()))?;
                out.extend_from_slice(&chunk);
                let _ = body.flow_control().release_capacity(chunk.len());
            }
            let _ = parsed;
            Ok(H2Response {
                status,
                headers: response_headers,
                body: out,
                stream_id: 0,
            })
        };
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| H2Error::timeout("HTTP/2 request timed out"))?
    }

    /// Worker thread loop owning the tokio runtime and persistent h2 connection.
    fn worker_main(
        cfg: H2ConnectionConfig,
        commands: Receiver<Command>,
        init: Sender<Result<(), H2Error>>,
    ) {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = init.send(Err(H2Error::connect(e.to_string())));
                return;
            }
        };
        let mut state: Option<(client::SendRequest<Bytes>, tokio::task::JoinHandle<()>)> =
            match runtime.block_on(connect_h2(&cfg)) {
                Ok(s) => {
                    let _ = init.send(Ok(()));
                    Some(s)
                }
                Err(e) => {
                    let _ = init.send(Err(e));
                    return;
                }
            };
        while let Ok(cmd) = commands.recv() {
            match cmd {
                Command::Close => break,
                Command::Get {
                    url,
                    headers,
                    reply,
                } => {
                    let res = run_with_retry(
                        &runtime,
                        &cfg,
                        &mut state,
                        "GET",
                        &url,
                        &headers,
                        &[],
                    );
                    let _ = reply.send(res);
                }
                Command::Post {
                    url,
                    headers,
                    content,
                    reply,
                } => {
                    let res = run_with_retry(
                        &runtime,
                        &cfg,
                        &mut state,
                        "POST",
                        &url,
                        &headers,
                        &content,
                    );
                    let _ = reply.send(res);
                }
            }
        }
        if let Some((_, handle)) = state.take() {
            handle.abort();
        }
    }

    /// Sends a request, reconnecting once on connection/protocol errors.
    fn run_with_retry(
        runtime: &tokio::runtime::Runtime,
        cfg: &H2ConnectionConfig,
        state: &mut Option<(client::SendRequest<Bytes>, tokio::task::JoinHandle<()>)>,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        content: &[u8],
    ) -> Result<H2Response, H2Error> {
        let mut last_err = None;
        for attempt in 0..2 {
            if state.is_none() {
                match runtime.block_on(connect_h2(cfg)) {
                    Ok(s) => *state = Some(s),
                    Err(e) => {
                        last_err = Some(e);
                        if attempt == 1 {
                            break;
                        }
                        continue;
                    }
                }
            }
            let (send_req, _) = state.as_mut().unwrap();
            let result = runtime.block_on(send_h2_request(
                send_req,
                method,
                url,
                headers,
                content,
                cfg.timeout,
            ));
            match result {
                Ok(resp) => return Ok(resp),
                Err(e) => {
                    if let Some((_, handle)) = state.take() {
                        handle.abort();
                    }
                    last_err = Some(e);
                    if attempt == 1 {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| H2Error::protocol("HTTP/2 request failed")))
    }

    /// Default connection factory creating real JA3 TLS 1.3 + h2 connections.
    pub fn default_factory() -> H2ConnectionFactory {
        Arc::new(|cfg| {
            let conn: Arc<dyn H2Connection> = DefaultH2Connection::connect(cfg)?;
            Ok(conn)
        })
    }
}

/// Source address/proxy entry for the fan-out connection pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAddress {
    pub ip: String,
    pub family: String,
    pub interface_alias: String,
    pub proxy_url: Option<String>,
}

impl SourceAddress {
    /// Display value used for logging and dedupe.
    pub fn display(&self) -> String {
        self.proxy_url.clone().unwrap_or_else(|| self.ip.clone())
    }
    /// IP passed to the connection factory as `source_ip`.
    pub fn bind_ip(&self) -> Option<String> {
        if self.interface_alias == "direct" {
            None
        } else {
            Some(self.ip.clone())
        }
    }
}

/// One pooled connection and its serialization lock.
pub struct ConnectionSlot {
    pub source: SourceAddress,
    pub connection: Arc<dyn transport::H2Connection>,
    pub lock: Mutex<()>,
}

impl ConnectionSlot {
    /// Closes the underlying connection.
    pub fn close(&self) {
        self.connection.close();
    }
}

/// Normalizes a proxy pool into deduplicated optional proxy URLs (`None` = direct).
pub fn normalize_fanout_sources(
    proxy_pool: Option<&[String]>,
    proxy: Option<&str>,
) -> Vec<Option<String>> {
    let raw: Vec<String> = if let Some(pool) = proxy_pool {
        pool.to_vec()
    } else if let Some(proxy) = proxy {
        proxy.split(',').map(|s| s.trim().to_string()).collect()
    } else {
        vec![]
    };
    let mut values = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in raw {
        let item = item.trim().to_string();
        let (key, value) = if item.is_empty()
            || item.eq_ignore_ascii_case("none")
            || item.eq_ignore_ascii_case("direct")
        {
            ("direct".to_string(), None)
        } else {
            (item.to_lowercase(), Some(item))
        };
        if seen.insert(key) {
            values.push(value);
        }
    }
    values
}

/// Header/cookie state shared by the fan-out client and its fallback adapter.
struct HeaderState {
    headers: RwLock<Vec<(String, String)>>,
    cookies: RwLock<Vec<(String, String)>>,
}

impl HeaderState {
    /// Builds the request header list with stored headers, cookies and method metadata.
    fn build(&self, method: &str, extra: Option<&[(String, String)]>) -> Vec<(String, String)> {
        /// Inserts or replaces a header in the lowercase-name header list.
        fn set_header(map: &mut Vec<(String, String)>, name: &str, value: &str) {
            let lower = name.to_ascii_lowercase();
            if let Some(existing) = map.iter_mut().find(|(k, _)| *k == lower) {
                existing.1 = value.to_string();
            } else {
                map.push((lower, value.to_string()));
            }
        }
        let mut map: Vec<(String, String)> = Vec::new();
        for (k, v) in self.headers.read().unwrap().iter() {
            set_header(&mut map, k, v);
        }
        if let Some(extra) = extra {
            for (k, v) in extra {
                set_header(&mut map, k, v);
            }
        }
        if !map.iter().any(|(k, _)| k == "cookie") {
            let cookies = self.cookies.read().unwrap();
            if !cookies.is_empty() {
                let joined = cookies
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                set_header(&mut map, "cookie", &joined);
            }
        }
        if method.eq_ignore_ascii_case("POST")
            && !map.iter().any(|(k, _)| k == "content-type")
        {
            set_header(&mut map, "content-type", "application/x-www-form-urlencoded");
        }
        map
    }
}

/// Default client: uses the JA3-camouflaged TLS 1.3/H2 transport for HTTPS
/// requests to the configured Bilibili ticket host and the `ureq` fallback for
/// every other host or non-HTTPS URL.
pub struct Ja3H2Client {
    state: HeaderState,
    healthcheck_host: String,
    timeout: Duration,
    proxy_url: Option<String>,
    connection_factory: transport::H2ConnectionFactory,
    slots: Mutex<HashMap<(String, u16), Vec<Arc<ConnectionSlot>>>>,
    fallback: UreqH2Client,
}

impl Ja3H2Client {
    /// Creates the JA3 H2 client from client configuration (headers, cookies, proxy, timeouts).
    pub fn new(
        cfg: H2ClientConfig,
        connection_factory: transport::H2ConnectionFactory,
    ) -> Result<Self, H2Error> {
        let fallback = UreqH2Client::new(H2ClientConfig {
            http2: cfg.http2,
            proxy: cfg.proxy.clone(),
            proxy_pool: cfg.proxy_pool.clone(),
            connections_per_source_ip: cfg.connections_per_source_ip,
            connect_timeout: cfg.connect_timeout,
            read_timeout: cfg.read_timeout,
            headers: cfg.headers.clone(),
            cookies: cfg.cookies.clone(),
            healthcheck_url: cfg.healthcheck_url.clone(),
            healthcheck_host: cfg.healthcheck_host.clone(),
        })?;
        let sources = normalize_fanout_sources(cfg.proxy_pool.as_deref(), cfg.proxy.as_deref());
        let proxy_url = sources.into_iter().flatten().next();
        let mut cookies: Vec<(String, String)> = Vec::new();
        for (name, value) in cfg.cookies {
            if let Some(existing) = cookies.iter_mut().find(|(k, _)| k == &name) {
                existing.1 = value;
            } else {
                cookies.push((name, value));
            }
        }
        Ok(Self {
            state: HeaderState {
                headers: RwLock::new(cfg.headers),
                cookies: RwLock::new(cookies),
            },
            healthcheck_host: cfg.healthcheck_host,
            timeout: cfg.read_timeout.max(cfg.connect_timeout),
            proxy_url,
            connection_factory,
            slots: Mutex::new(HashMap::new()),
            fallback,
        })
    }

    /// Returns whether `url` should use the JA3 TLS/H2 transport instead of the fallback.
    fn should_use_ja3(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        parsed.scheme().eq_ignore_ascii_case("https")
            && parsed
                .host_str()
                .map(|h| h.eq_ignore_ascii_case(&self.healthcheck_host))
                .unwrap_or(false)
    }

    /// Builds one JA3 TLS/H2 connection for `host:port`.
    fn build_connection(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Arc<dyn transport::H2Connection>, H2Error> {
        let factory = self.connection_factory.clone();
        factory(transport::H2ConnectionConfig {
            remote_host: host.to_string(),
            source_ip: None,
            port,
            sni: Some(host.to_string()),
            family: "auto".into(),
            timeout: self.timeout,
            proxy_url: self.proxy_url.clone(),
            assert_ja: true,
        })
    }

    /// Returns (creating lazily if needed) the connection pool for `host:port`.
    fn ensure_pool(
        &self,
        host: &str,
        port: u16,
    ) -> Result<Vec<Arc<ConnectionSlot>>, H2Error> {
        let key = (host.to_string(), port);
        if let Some(pool) = self.slots.lock().unwrap().get(&key) {
            // An emptied pool (all slots discarded after failures) must be rebuilt
            // instead of returning an empty vector to callers indexing pool[0].
            if !pool.is_empty() {
                return Ok(pool.clone());
            }
        }
        let connection = self.build_connection(host, port)?;
        let source = SourceAddress {
            ip: "direct".into(),
            family: "auto".into(),
            interface_alias: "direct".into(),
            proxy_url: self.proxy_url.clone(),
        };
        let slots = vec![Arc::new(ConnectionSlot {
            source,
            connection,
            lock: Mutex::new(()),
        })];
        self.slots.lock().unwrap().insert(key, slots.clone());
        Ok(slots)
    }

    /// Removes and closes a failed pooled connection.
    fn discard_slot(&self, host: &str, port: u16, slot: &Arc<ConnectionSlot>) {
        let removed = {
            let mut slots = self.slots.lock().unwrap();
            if let Some(pool) = slots.get_mut(&(host.to_string(), port)) {
                let len = pool.len();
                pool.retain(|s| !Arc::ptr_eq(s, slot));
                pool.len() != len
            } else {
                false
            }
        };
        if removed {
            slot.close();
        }
    }

    /// Sends a GET/HEAD/POST request over the JA3 H2 connection, reconnecting once on failure.
    fn request_ja3(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        content: &[u8],
    ) -> Result<H2Response, H2Error> {
        let parsed = Url::parse(url).map_err(|e| H2Error::connect(e.to_string()))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| H2Error::connect("URL must include a hostname"))?
            .to_string();
        let port = parsed.port().unwrap_or(443);
        let mut last_err = None;
        for attempt in 0..2 {
            let pool = self.ensure_pool(&host, port)?;
            let Some(slot) = pool.first().cloned() else {
                return Err(H2Error::connect(format!(
                    "no available JA3 H2 connections for {host}"
                )));
            };
            let result = {
                let _guard = slot.lock.lock().unwrap();
                if method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD") {
                    slot.connection.get(url, headers)
                } else {
                    slot.connection.post(url, headers, content)
                }
            };
            match result {
                Ok(resp) => return Ok(resp),
                Err(e) => {
                    self.discard_slot(&host, port, &slot);
                    last_err = Some(e);
                    if attempt == 1 {
                        break;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| H2Error::protocol("HTTP/2 request failed")))
    }
}

impl AbstractH2Client for Ja3H2Client {
    /// Replaces stored headers and mirrors them into the fallback adapter.
    fn replace_headers(&self, headers: Vec<(String, String)>) {
        *self.state.headers.write().unwrap() = headers.clone();
        self.fallback.replace_headers(headers);
    }
    /// Stores a cookie and mirrors it into the fallback adapter.
    fn set_cookie(&self, name: &str, value: &str, domain: &str) {
        let mut cookies = self.state.cookies.write().unwrap();
        if let Some(existing) = cookies.iter_mut().find(|(k, _)| k == name) {
            existing.1 = value.to_string();
        } else {
            cookies.push((name.to_string(), value.to_string()));
        }
        drop(cookies);
        self.fallback.set_cookie(name, value, domain);
    }
    /// Sends a HEAD request via the JA3 path or fallback.
    fn head(&self, url: &str) -> Result<H2Response, H2Error> {
        if !self.should_use_ja3(url) {
            self.fallback.replace_headers(self.state.build("GET", None));
            return self.fallback.head(url);
        }
        let resp = self.request_ja3("GET", url, &self.state.build("GET", None), &[])?;
        Ok(H2Response {
            body: Vec::new(),
            ..resp
        })
    }
    /// Sends a GET request over JA3 H2 (show host) or the fallback adapter.
    fn get(&self, url: &str, params: Option<&Value>) -> Result<H2Response, H2Error> {
        if !self.should_use_ja3(url) {
            self.fallback.replace_headers(self.state.build("GET", None));
            return self.fallback.get(url, params);
        }
        let url = UreqH2Client::append_params(url, params);
        self.request_ja3("GET", &url, &self.state.build("GET", None), &[])
    }
    /// Sends a POST request over JA3 H2 (show host) or the fallback adapter.
    fn post(
        &self,
        url: &str,
        data: Option<&Value>,
        json: Option<&Value>,
    ) -> Result<H2Response, H2Error> {
        let mut headers = Vec::new();
        if json.is_some() {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        } else if data.is_some() {
            headers.push((
                "content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ));
        }
        if !self.should_use_ja3(url) {
            self.fallback
                .replace_headers(self.state.build("POST", Some(&headers)));
            return self.fallback.post(url, data, json);
        }
        let body = if let Some(j) = json {
            serde_json::to_vec(j).map_err(|e| H2Error::connect(e.to_string()))?
        } else {
            UreqH2Client::form_body(data).into_bytes()
        };
        self.request_ja3("POST", url, &self.state.build("POST", Some(&headers)), &body)
    }
    /// Closes pooled connections and the fallback adapter.
    fn close(&self) {
        let slots: Vec<Arc<ConnectionSlot>> = {
            let mut guard = self.slots.lock().unwrap();
            let all = guard.values().cloned().flatten().collect();
            guard.clear();
            all
        };
        for slot in slots {
            slot.close();
        }
        self.fallback.close();
    }
}

/// Builds the default factory producing JA3-fingerprinted single-connection H2 clients.
pub fn default_ja3_h2_factory() -> H2ClientFactory {
    Arc::new(|cfg| {
        let client = Ja3H2Client::new(cfg, transport::default_factory())?;
        Ok(Arc::new(client))
    })
}

/// Port of `ProxyPoolCreateV2FanoutJA3H2Client`: broadcasts `createV2` across
/// every pooled proxy/source connection and picks the best response.
pub struct FanoutH2Client {
    state: HeaderState,
    sources: Vec<SourceAddress>,
    connections_per_source_ip: usize,
    healthcheck_url: String,
    healthcheck_host: String,
    timeout: Duration,
    connection_factory: transport::H2ConnectionFactory,
    pools: Mutex<HashMap<(String, u16), Vec<Arc<ConnectionSlot>>>>,
    fallback: UreqH2Client,
}

impl FanoutH2Client {
    /// Creates the client, runs the source healthcheck, and builds the initial pool.
    pub fn new(
        proxy_pool: Option<&[String]>,
        proxy: Option<&str>,
        connections_per_source_ip: usize,
        healthcheck_url: &str,
        healthcheck_host: &str,
        timeout: Duration,
        connection_factory: transport::H2ConnectionFactory,
    ) -> Result<Self, H2Error> {
        let proxies = normalize_fanout_sources(proxy_pool, proxy);
        let proxies = if proxies.is_empty() {
            vec![None]
        } else {
            proxies
        };
        let sources: Vec<SourceAddress> = proxies
            .iter()
            .enumerate()
            .map(|(index, proxy)| SourceAddress {
                ip: if proxy.is_none() {
                    "direct".into()
                } else {
                    format!("proxy-{}", index + 1)
                },
                family: "auto".into(),
                interface_alias: if proxy.is_none() {
                    "direct".into()
                } else {
                    "proxy".into()
                },
                proxy_url: proxy.clone(),
            })
            .collect();
        let state = HeaderState {
            headers: RwLock::new(Vec::new()),
            cookies: RwLock::new(Vec::new()),
        };
        let fallback = UreqH2Client::new(H2ClientConfig {
            http2: true,
            proxy: proxy.map(str::to_string),
            proxy_pool: None,
            connections_per_source_ip,
            connect_timeout: timeout,
            read_timeout: timeout,
            headers: Vec::new(),
            cookies: Vec::new(),
            healthcheck_url: healthcheck_url.to_string(),
            healthcheck_host: healthcheck_host.to_string(),
        })?;
        let mut client = Self {
            state,
            sources,
            connections_per_source_ip: connections_per_source_ip.max(1),
            healthcheck_url: healthcheck_url.to_string(),
            healthcheck_host: healthcheck_host.to_string(),
            timeout,
            connection_factory,
            pools: Mutex::new(HashMap::new()),
            fallback,
        };
        client.init_healthchecked_pool()?;
        Ok(client)
    }

    /// Builds one connection for a source/port using the injected factory.
    fn build_connection(
        &self,
        host: &str,
        port: u16,
        source: &SourceAddress,
    ) -> Result<Arc<dyn transport::H2Connection>, H2Error> {
        let factory = self.connection_factory.clone();
        factory(transport::H2ConnectionConfig {
            remote_host: host.to_string(),
            source_ip: source.bind_ip(),
            port,
            sni: Some(host.to_string()),
            family: source.family.clone(),
            timeout: self.timeout,
            proxy_url: source.proxy_url.clone(),
            assert_ja: true,
        })
    }

    /// Runs healthchecks for all sources and creates the initial slot pool.
    fn init_healthchecked_pool(&mut self) -> Result<(), H2Error> {
        let mut passed: HashMap<String, usize> = HashMap::new();
        for source in self.sources.clone() {
            passed.insert(source.ip.clone(), 0);
            for _ in 0..self.connections_per_source_ip {
                if let Ok(conn) =
                    self.build_connection(&self.healthcheck_host, 443, &source)
                {
                    let headers = self.state.build("GET", None);
                    let ok = conn
                        .get(&self.healthcheck_url, &headers)
                        .map(|r| r.status.map(|s| s < 500).unwrap_or(false))
                        .unwrap_or(false);
                    conn.close();
                    if ok {
                        *passed.entry(source.ip.clone()).or_insert(0) += 1;
                    }
                }
            }
        }
        let available: Vec<SourceAddress> = self
            .sources
            .iter()
            .filter(|s| passed.get(&s.ip).copied().unwrap_or(0) > 0)
            .cloned()
            .collect();
        if available.is_empty() {
            return Err(H2Error::connect("no H2 source passed healthcheck"));
        }
        let mut slots = Vec::new();
        for source in &available {
            for _ in 0..self.connections_per_source_ip {
                let connection =
                    self.build_connection(&self.healthcheck_host, 443, source)?;
                slots.push(Arc::new(ConnectionSlot {
                    source: source.clone(),
                    connection,
                    lock: Mutex::new(()),
                }));
            }
        }
        self.pools
            .lock()
            .unwrap()
            .insert((self.healthcheck_host.clone(), 443), slots);
        Ok(())
    }

    /// Returns (creating if needed) the pool of connections for a host/port.
    fn ensure_pool(&self, host: &str, port: u16) -> Result<Vec<Arc<ConnectionSlot>>, H2Error> {
        let key = (host.to_string(), port);
        if let Some(pool) = self.pools.lock().unwrap().get(&key) {
            // An emptied pool (every slot discarded after failures) must be rebuilt.
            if !pool.is_empty() {
                return Ok(pool.clone());
            }
        }
        let available: Vec<SourceAddress> = self
            .sources
            .iter()
            .filter(|s| {
                // available sources are those that passed the healthcheck
                self.pools
                    .lock()
                    .unwrap()
                    .get(&(self.healthcheck_host.clone(), 443))
                    .map(|p| p.iter().any(|slot| slot.source.ip == s.ip))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        let mut slots = Vec::new();
        for source in available {
            for _ in 0..self.connections_per_source_ip {
                let connection = self.build_connection(host, port, &source)?;
                slots.push(Arc::new(ConnectionSlot {
                    source: source.clone(),
                    connection,
                    lock: Mutex::new(()),
                }));
            }
        }
        if slots.is_empty() {
            return Err(H2Error::connect(format!(
                "no available H2 connections for {host}"
            )));
        }
        self.pools.lock().unwrap().insert(key, slots.clone());
        Ok(slots)
    }

    /// Removes and closes a slot from a pool.
    fn discard_slot(&self, host: &str, port: u16, slot: &Arc<ConnectionSlot>) {
        let removed = {
            let mut pools = self.pools.lock().unwrap();
            if let Some(pool) = pools.get_mut(&(host.to_string(), port)) {
                let len = pool.len();
                pool.retain(|s| !Arc::ptr_eq(s, slot));
                pool.len() != len
            } else {
                false
            }
        };
        if removed {
            slot.close();
        }
    }

    /// Returns whether a URL should use the regular ureq fallback.
    fn should_use_fallback(&self, url: &str) -> bool {
        Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .map(|h| h != self.healthcheck_host.to_ascii_lowercase())
            .unwrap_or(true)
    }

    /// Returns whether a URL targets the fan-out `createV2` path.
    fn should_fanout_create_v2(&self, url: &str) -> bool {
        let Ok(parsed) = Url::parse(url) else {
            return false;
        };
        let host_ok = parsed
            .host_str()
            .map(|h| h.eq_ignore_ascii_case(&self.healthcheck_host))
            .unwrap_or(false);
        let decoded = percent_encoding::percent_decode_str(parsed.path())
            .decode_utf8_lossy()
            .to_lowercase();
        host_ok && decoded.contains("createv2")
    }

    /// Sends a request on each slot in parallel and picks the best response.
    fn fanout_request(
        &self,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        content: Vec<u8>,
    ) -> Result<H2Response, H2Error> {
        let parsed = Url::parse(url).map_err(|e| H2Error::connect(e.to_string()))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| H2Error::connect("URL must include a hostname"))?
            .to_string();
        let port = parsed.port().unwrap_or(443);
        let pool = self.ensure_pool(&host, port)?;
        let mut outcomes: Vec<Result<(Arc<ConnectionSlot>, H2Response), (Arc<ConnectionSlot>, H2Error)>> =
            Vec::new();
        std::thread::scope(|scope| {
            let handles: Vec<_> = pool
                .iter()
                .map(|slot| {
                    let slot = slot.clone();
                    let headers = headers.clone();
                    let content = content.clone();
                    scope.spawn(move || {
                        let res = {
                            let _guard = slot.lock.lock().unwrap();
                            if method.eq_ignore_ascii_case("GET") {
                                slot.connection.get(url, &headers)
                            } else {
                                slot.connection.post(url, &headers, &content)
                            }
                        };
                        (slot, res)
                    })
                })
                .collect();
            for h in handles {
                if let Ok((slot, res)) = h.join() {
                    match res {
                        Ok(resp) => outcomes.push(Ok((slot, resp))),
                        Err(e) => outcomes.push(Err((slot, e))),
                    }
                }
            }
        });
        let mut first_429: Option<H2Response> = None;
        let mut first_412: Option<H2Response> = None;
        let mut first_900001: Option<H2Response> = None;
        let mut first_other: Option<H2Response> = None;
        let mut last_exc: Option<H2Error> = None;
        let mut success: Option<H2Response> = None;
        for outcome in outcomes {
            match outcome {
                Err((slot, err)) => {
                    last_exc = Some(err);
                    self.discard_slot(&host, port, &slot);
                }
                Ok((slot, response)) => {
                    let status = response.status.unwrap_or(0);
                    if status == 200 {
                        let errno = response
                            .json()
                            .ok()
                            .and_then(|v| {
                                v.get("errno")
                                    .or_else(|| v.get("code"))
                                    .and_then(|n| n.as_i64())
                            });
                        if errno != Some(900001) {
                            success = Some(response);
                        } else if first_900001.is_none() {
                            first_900001 = Some(response);
                        }
                    } else if status == 429 && first_429.is_none() {
                        first_429 = Some(response);
                    } else if status == 412 {
                        if first_412.is_none() {
                            first_412 = Some(response);
                        }
                        self.discard_slot(&host, port, &slot);
                    } else if status != 200 && status != 429 && first_other.is_none() {
                        first_other = Some(response);
                    }
                }
            }
        }
        if let Some(resp) = success {
            return Ok(resp);
        }
        if let Some(resp) = first_900001 {
            return Ok(resp);
        }
        if let Some(resp) = first_429 {
            return Ok(resp);
        }
        if let Some(resp) = first_other {
            return Ok(resp);
        }
        if let Some(resp) = first_412 {
            return Ok(resp);
        }
        Err(last_exc.unwrap_or_else(|| H2Error::protocol("all fanout slots failed")))
    }

    /// Picks one pooled connection and retries other sources after an error.
    fn single_request(
        &self,
        method: &str,
        url: &str,
        headers: Vec<(String, String)>,
        content: Vec<u8>,
    ) -> Result<H2Response, H2Error> {
        let parsed = Url::parse(url).map_err(|e| H2Error::connect(e.to_string()))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| H2Error::connect("URL must include a hostname"))?
            .to_string();
        let port = parsed.port().unwrap_or(443);
        let mut last_exc = None;
        let mut failed_sources: std::collections::HashSet<String> = std::collections::HashSet::new();
        loop {
            let pool: Vec<Arc<ConnectionSlot>> = self
                .ensure_pool(&host, port)?
                .into_iter()
                .filter(|s| !failed_sources.contains(&s.source.ip))
                .collect();
            if pool.is_empty() {
                break;
            }
            let idx = (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(0))
                % pool.len();
            let slot = pool[idx].clone();
            let _guard = slot.lock.lock().unwrap();
            let res = if method.eq_ignore_ascii_case("GET") {
                slot.connection.get(url, &headers)
            } else {
                slot.connection.post(url, &headers, &content)
            };
            match res {
                Ok(resp) => return Ok(resp),
                Err(e) => {
                    last_exc = Some(e);
                    failed_sources.insert(slot.source.ip.clone());
                    self.discard_slot(&host, port, &slot);
                }
            }
        }
        Err(last_exc.unwrap_or_else(|| H2Error::connect("no available H2 connections")))
    }

    /// Dispatches a request to fan-out or single H2 (fallback is handled by callers).
    fn dispatch(
        &self,
        method: &str,
        url: &str,
        headers: Option<&[(String, String)]>,
        content: &[u8],
    ) -> Result<H2Response, H2Error> {
        let built = self.state.build(method, headers);
        if self.should_fanout_create_v2(url) {
            self.fanout_request(method, url, built, content.to_vec())
        } else {
            self.single_request(method, url, built, content.to_vec())
        }
    }
}

/// Builds a factory that constructs real proxy-pool fan-out H2 clients.
pub fn local_fanout_h2_factory() -> H2ClientFactory {
    Arc::new(|cfg| {
        let client = FanoutH2Client::new(
            cfg.proxy_pool.as_deref(),
            cfg.proxy.as_deref(),
            cfg.connections_per_source_ip,
            &cfg.healthcheck_url,
            &cfg.healthcheck_host,
            cfg.read_timeout.max(cfg.connect_timeout),
            transport::default_factory(),
        )?;
        if !cfg.headers.is_empty() {
            client.replace_headers(cfg.headers);
        }
        for (name, value) in cfg.cookies {
            client.set_cookie(&name, &value, ".bilibili.com");
        }
        Ok(Arc::new(client))
    })
}

impl AbstractH2Client for FanoutH2Client {
    /// Replaces stored headers and keeps the fallback adapter in sync.
    fn replace_headers(&self, headers: Vec<(String, String)>) {
        *self.state.headers.write().unwrap() = headers.clone();
        self.fallback.replace_headers(headers);
    }
    /// Stores a cookie and mirrors it into the fallback adapter.
    fn set_cookie(&self, name: &str, value: &str, domain: &str) {
        let mut cookies = self.state.cookies.write().unwrap();
        if let Some(existing) = cookies.iter_mut().find(|(k, _)| k == name) {
            existing.1 = value.to_string();
        } else {
            cookies.push((name.to_string(), value.to_string()));
        }
        drop(cookies);
        self.fallback.set_cookie(name, value, domain);
    }
    /// Sends a HEAD request via the regular H2 path or fallback.
    fn head(&self, url: &str) -> Result<H2Response, H2Error> {
        if self.should_use_fallback(url) {
            self.fallback
                .replace_headers(self.state.build("GET", None));
            return self.fallback.head(url);
        }
        let resp = self.dispatch("GET", url, None, &[])?;
        Ok(H2Response {
            body: Vec::new(),
            ..resp
        })
    }
    /// Sends a GET request, appending query parameters to the URL.
    fn get(&self, url: &str, params: Option<&Value>) -> Result<H2Response, H2Error> {
        if self.should_use_fallback(url) {
            self.fallback.replace_headers(self.state.build("GET", None));
            return self.fallback.get(url, params);
        }
        let url = UreqH2Client::append_params(url, params);
        self.dispatch("GET", &url, None, &[])
    }
    /// Sends a POST request with JSON or form-encoded body.
    fn post(
        &self,
        url: &str,
        data: Option<&Value>,
        json: Option<&Value>,
    ) -> Result<H2Response, H2Error> {
        let mut headers = Vec::new();
        if json.is_some() {
            headers.push(("content-type".to_string(), "application/json".to_string()));
        } else if data.is_some() {
            headers.push((
                "content-type".to_string(),
                "application/x-www-form-urlencoded".to_string(),
            ));
        }
        if self.should_use_fallback(url) {
            self.fallback
                .replace_headers(self.state.build("POST", Some(&headers)));
            return self.fallback.post(url, data, json);
        }
        let body = if let Some(j) = json {
            serde_json::to_vec(j).map_err(|e| H2Error::connect(e.to_string()))?
        } else {
            UreqH2Client::form_body(data).into_bytes()
        };
        self.dispatch("POST", url, Some(&headers), &body)
    }
    /// Closes all pooled connections and the fallback adapter.
    fn close(&self) {
        let slots: Vec<Arc<ConnectionSlot>> = {
            let mut pools = self.pools.lock().unwrap();
            let all = pools.values().cloned().flatten().collect();
            pools.clear();
            all
        };
        for slot in slots {
            slot.close();
        }
        self.fallback.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies proxy normalization keeps deduped direct entries.
    #[test]
    fn normalize_sources_dedupes_direct_and_proxies() {
        let got = normalize_fanout_sources(
            Some(&[
                "none".into(),
                "http://a:1".into(),
                "direct".into(),
                "HTTP://A:1".into(),
            ]),
            None,
        );
        assert_eq!(got, vec![None, Some("http://a:1".into())]);
    }

    /// Verifies proxy URL parsing extracts host and auth.
    #[test]
    fn proxy_url_parsing() {
        let p = parse_proxy_url("http://u:p@127.0.0.1:8080").unwrap();
        assert_eq!(p.host, "127.0.0.1");
        assert_eq!(p.port, 8080);
        assert_eq!(p.auth, Some(("u".into(), "p".into())));
    }

    /// Verifies an emptied JA3 connection pool is rebuilt instead of panicking on retry.
    #[test]
    fn ja3_pool_rebuilds_after_all_slots_discarded() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct FlakyConnection {
            calls: Arc<AtomicUsize>,
        }

        impl transport::H2Connection for FlakyConnection {
            /// Fails the first GET and succeeds on subsequent attempts.
            fn get(
                &self,
                _url: &str,
                _headers: &[(String, String)],
            ) -> Result<H2Response, H2Error> {
                if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                    return Err(H2Error::protocol("boom"));
                }
                Ok(H2Response {
                    status: Some(200),
                    headers: vec![],
                    body: br#"{"errno":0}"#.to_vec(),
                    stream_id: 1,
                })
            }
            /// Rejects POST requests, which the retry test never sends.
            fn post(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _content: &[u8],
            ) -> Result<H2Response, H2Error> {
                Err(H2Error::protocol("unexpected post"))
            }
            /// Closes the fake connection without releasing resources.
            fn close(&self) {}
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let shared = calls.clone();
        let factory: transport::H2ConnectionFactory = Arc::new(move |_cfg| {
            Ok(Arc::new(FlakyConnection {
                calls: shared.clone(),
            }))
        });
        let client = Ja3H2Client::new(
            H2ClientConfig {
                http2: true,
                proxy: None,
                proxy_pool: None,
                connections_per_source_ip: 1,
                connect_timeout: Duration::from_secs(1),
                read_timeout: Duration::from_secs(1),
                headers: vec![],
                cookies: vec![],
                healthcheck_url: "https://show.bilibili.com/".into(),
                healthcheck_host: "show.bilibili.com".into(),
            },
            factory,
        )
        .unwrap();
        let resp = client
            .get("https://show.bilibili.com/api/ticket/order/prepare", None)
            .unwrap();
        assert_eq!(resp.status, Some(200));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
