//! Proxy pool / backoff (port target: `util/proxy/*`). Only round-robin rotation so far.
#[derive(Debug, Default)]
pub struct ProxyPool {
    proxies: Vec<String>,
    next: usize,
}

impl ProxyPool {
    /// Parse comma/newline separated list; `none`/empty entries mean direct connection.
    pub fn parse(s: &str) -> Self {
        let proxies = s
            .split([',', '\n'])
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| {
                if p.eq_ignore_ascii_case("none") {
                    String::new()
                } else {
                    p.to_string()
                }
            })
            .collect();
        Self { proxies, next: 0 }
    }
    pub fn len(&self) -> usize {
        self.proxies.len()
    }
    pub fn is_empty(&self) -> bool {
        self.proxies.is_empty()
    }
    /// Next proxy (None = direct).
    pub fn rotate(&mut self) -> Option<&str> {
        if self.proxies.is_empty() {
            return None;
        }
        let p = &self.proxies[self.next % self.proxies.len()];
        self.next += 1;
        if p.is_empty() {
            None
        } else {
            Some(p)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn rotates() {
        let mut p = super::ProxyPool::parse("http://a:1, none\nhttp://b:2");
        assert_eq!(p.len(), 3);
        assert_eq!(p.rotate(), Some("http://a:1"));
        assert_eq!(p.rotate(), None);
        assert_eq!(p.rotate(), Some("http://b:2"));
        assert_eq!(p.rotate(), Some("http://a:1"));
    }
}
