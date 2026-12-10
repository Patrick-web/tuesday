//! How requests reach monday.com. `HttpTransport` is the real one; `ScriptedTransport`
//! answers from canned responses for tests (no network, no calls spent).

use std::{sync::Arc, time::Duration};

use futures::future::BoxFuture;
use parking_lot::Mutex;

pub const API_URL: &str = "https://api.monday.com/v2";
pub const API_VERSION: &str = "2026-10";

#[derive(Clone, Debug)]
pub struct RawResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RawResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

pub trait Transport: Send + Sync + 'static {
    /// POST a GraphQL body (JSON) with the given token.
    fn post(&self, token: String, body: String) -> BoxFuture<'static, Result<RawResponse, String>>;
    /// Wait without blocking a thread (used for backoff).
    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()>;
}

/// Real HTTP over a private two-thread tokio runtime. The returned futures are plain
/// `JoinHandle`s, so any executor (GPUI's included) can await them.
pub struct HttpTransport {
    runtime: Arc<tokio::runtime::Runtime>,
    client: reqwest::Client,
}

impl HttpTransport {
    pub fn new() -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tuesday-http")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let client = reqwest::Client::builder()
            .user_agent("Tuesday/0.1")
            .gzip(true)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(32)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            runtime: Arc::new(runtime),
            client,
        })
    }
}

impl Transport for HttpTransport {
    fn post(&self, token: String, body: String) -> BoxFuture<'static, Result<RawResponse, String>> {
        let client = self.client.clone();
        let handle = self.runtime.spawn(async move {
            let response = client
                .post(API_URL)
                .header("Authorization", token)
                .header("API-Version", API_VERSION)
                .header("Content-Type", "application/json")
                .body(body)
                .send()
                .await
                .map_err(|e| e.to_string())?;
            let status = response.status().as_u16();
            let headers = response
                .headers()
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
                .collect();
            let body = response.bytes().await.map_err(|e| e.to_string())?.to_vec();
            Ok(RawResponse {
                status,
                headers,
                body,
            })
        });
        Box::pin(async move { handle.await.map_err(|e| e.to_string())? })
    }

    fn sleep(&self, duration: Duration) -> BoxFuture<'static, ()> {
        // Build the timer inside the runtime: `tokio::time::sleep` needs one at creation,
        // and callers (GPUI's executor) have none. Creating it here crashed the app when
        // a request was retried.
        let handle = self
            .runtime
            .spawn(async move { tokio::time::sleep(duration).await });
        Box::pin(async move {
            let _ = handle.await;
        })
    }
}

/// Answers requests from a list of (text the request body must contain, response).
/// Each rule can answer any number of times; the first matching rule wins.
#[derive(Default)]
pub struct ScriptedTransport {
    rules: Mutex<Vec<Rule>>,
    pub requests: Mutex<Vec<String>>,
}

struct Rule {
    contains: String,
    response: RawResponse,
    remaining: Option<usize>,
}

impl ScriptedTransport {
    pub fn new() -> Self {
        Self::default()
    }

    /// Answer every request containing `contains` with `body` (HTTP 200).
    pub fn on(self, contains: &str, body: impl Into<String>) -> Self {
        self.push(contains, 200, vec![], body.into(), None);
        self
    }

    /// Answer the next `times` matching requests, then fall through to later rules.
    pub fn on_times(
        self,
        contains: &str,
        times: usize,
        status: u16,
        headers: Vec<(String, String)>,
        body: impl Into<String>,
    ) -> Self {
        self.push(contains, status, headers, body.into(), Some(times));
        self
    }

    fn push(
        &self,
        contains: &str,
        status: u16,
        headers: Vec<(String, String)>,
        body: String,
        remaining: Option<usize>,
    ) {
        self.rules.lock().push(Rule {
            contains: contains.to_string(),
            response: RawResponse {
                status,
                headers,
                body: body.into_bytes(),
            },
            remaining,
        });
    }
}

impl Transport for ScriptedTransport {
    fn post(
        &self,
        _token: String,
        body: String,
    ) -> BoxFuture<'static, Result<RawResponse, String>> {
        self.requests.lock().push(body.clone());
        let mut rules = self.rules.lock();
        let found = rules
            .iter_mut()
            .find(|r| body.contains(&r.contains) && r.remaining != Some(0));
        let result = match found {
            Some(rule) => {
                if let Some(n) = rule.remaining.as_mut() {
                    *n -= 1;
                }
                Ok(rule.response.clone())
            }
            None => Err(format!(
                "no scripted response for request: {}",
                &body[..body.len().min(200)]
            )),
        };
        Box::pin(async move { result })
    }

    fn sleep(&self, _duration: Duration) -> BoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

#[cfg(test)]
mod sleep_tests {
    use super::*;

    /// Backoff waits are awaited from GPUI's executor, which has no tokio runtime.
    /// This used to panic ("there is no reactor running") and crash the app.
    #[test]
    fn sleep_works_outside_tokio() {
        let t = HttpTransport::new().unwrap();
        let started = std::time::Instant::now();
        futures::executor::block_on(t.sleep(Duration::from_millis(20)));
        assert!(started.elapsed() >= Duration::from_millis(20));
    }
}
