//! monday.com GraphQL client: one place for auth, call counting, rate limits and
//! retries. Queries live in `queries`. See docs/plan.md, sections 1 and 3.

pub mod queries;
pub mod token;
pub mod transport;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

pub use token::{KeychainToken, StaticToken, TokenSource};
pub use transport::{HttpTransport, RawResponse, ScriptedTransport, Transport};

/// Half of the server's limit of 80 concurrent requests.
pub const MAX_CONCURRENT: usize = 40;
const MAX_RETRIES: u32 = 4;

#[derive(Debug, Clone, thiserror::Error)]
pub enum ApiError {
    #[error("the monday.com token was rejected; sign in again")]
    Unauthorized,
    #[error("today's monday.com API call limit is used up")]
    DailyLimit,
    #[error("monday.com rate limit: retry in {0:?}")]
    RateLimited(Duration),
    #[error("monday.com rejected the request: {0}")]
    GraphQl(String),
    #[error("monday.com returned HTTP {status}: {body}")]
    Http { status: u16, body: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("unexpected response: {0}")]
    Decode(String),
    #[error("{0}")]
    Token(String),
}

impl ApiError {
    /// Worth retrying later without changing anything (keeps optimistic edits queued).
    pub fn is_transient(&self) -> bool {
        matches!(self, Self::RateLimited(_) | Self::Network(_))
            || matches!(self, Self::Http { status, .. } if *status >= 500)
    }
}

/// One HTTP request to monday.com, reported to the call ledger.
#[derive(Debug, Clone)]
pub struct CallRecord {
    pub op: &'static str,
    pub ms: u64,
    pub status: u16,
    pub complexity: Option<u64>,
    pub error: Option<String>,
    /// Remaining complexity budget this minute, from the response.
    pub complexity_left: Option<u64>,
}

/// Receives every HTTP request made (the store counts them against the daily cap).
pub trait CallObserver: Send + Sync + 'static {
    fn on_call(&self, record: &CallRecord);
}

impl CallObserver for () {
    fn on_call(&self, _: &CallRecord) {}
}

#[derive(Clone)]
pub struct Client {
    transport: Arc<dyn Transport>,
    token: Arc<dyn TokenSource>,
    observer: Arc<dyn CallObserver>,
    permits: Arc<tokio::sync::Semaphore>,
}

impl Client {
    pub fn new(
        transport: Arc<dyn Transport>,
        token: Arc<dyn TokenSource>,
        observer: Arc<dyn CallObserver>,
    ) -> Self {
        Self {
            transport,
            token,
            observer,
            permits: Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT)),
        }
    }

    /// Run a query and return its `data`. Every query should select
    /// `complexity { query after }` so usage gets recorded.
    pub async fn query(
        &self,
        op: &'static str,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        let body = json!({ "query": query, "variables": variables }).to_string();
        let mut attempt = 0;
        loop {
            match self.send_once(op, body.clone()).await {
                Err(ApiError::RateLimited(wait)) if attempt < MAX_RETRIES => {
                    attempt += 1;
                    self.transport.sleep(wait).await;
                }
                Err(ApiError::Network(_)) if attempt < MAX_RETRIES => {
                    attempt += 1;
                    self.transport
                        .sleep(Duration::from_millis(500 << attempt))
                        .await;
                }
                Err(ApiError::Http { status, .. }) if status >= 500 && attempt < MAX_RETRIES => {
                    attempt += 1;
                    self.transport
                        .sleep(Duration::from_millis(500 << attempt))
                        .await;
                }
                other => return other,
            }
        }
    }

    async fn send_once(&self, op: &'static str, body: String) -> Result<Value, ApiError> {
        let waited = Instant::now();
        let token = self.token.token().map_err(ApiError::Token)?;
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let started = Instant::now();
        log::debug!("{op}: token and permit took {:?}", started - waited);
        let result = self.transport.post(token, body).await;
        let ms = started.elapsed().as_millis() as u64;
        log::debug!("{op}: {ms} ms");
        let raw = match result {
            Ok(raw) => raw,
            Err(e) => {
                self.observer.on_call(&CallRecord {
                    op,
                    ms,
                    status: 0,
                    complexity: None,
                    complexity_left: None,
                    error: Some(e.clone()),
                });
                return Err(ApiError::Network(e));
            }
        };
        let parsed: Option<Value> = serde_json::from_slice(&raw.body).ok();
        let complexity = parsed
            .as_ref()
            .and_then(|v| v.pointer("/data/complexity/query"))
            .and_then(Value::as_u64);
        let complexity_left = parsed
            .as_ref()
            .and_then(|v| v.pointer("/data/complexity/after"))
            .and_then(Value::as_u64);
        let outcome = interpret(&raw, parsed);
        self.observer.on_call(&CallRecord {
            op,
            ms,
            status: raw.status,
            complexity,
            complexity_left,
            error: outcome.as_ref().err().map(|e| e.to_string()),
        });
        outcome
    }
}

/// Turn a raw response into `data` or a typed error. monday reports errors either as
/// GraphQL `errors` (often with HTTP 200) or as legacy `error_code` / `error_message`.
fn interpret(raw: &RawResponse, parsed: Option<Value>) -> Result<Value, ApiError> {
    let retry_after = |v: Option<&Value>| {
        let from_body = v
            .and_then(|v| {
                v.pointer("/errors/0/extensions/retry_in_seconds")
                    .or_else(|| {
                        v.pointer("/errors/0/extensions/complexity_budget_reset_in_x_seconds")
                    })
                    .or_else(|| v.pointer("/retry_in_seconds"))
            })
            .and_then(Value::as_u64);
        let from_header = raw
            .header("retry-after")
            .and_then(|s| s.trim().parse::<u64>().ok());
        Duration::from_secs(from_body.or(from_header).unwrap_or(5).clamp(1, 60))
    };
    if raw.status == 401 || raw.status == 403 {
        return Err(ApiError::Unauthorized);
    }
    if raw.status == 429 {
        return Err(ApiError::RateLimited(retry_after(parsed.as_ref())));
    }
    let Some(v) = parsed else {
        let body = String::from_utf8_lossy(&raw.body)
            .chars()
            .take(300)
            .collect();
        return Err(if raw.status >= 400 {
            ApiError::Http {
                status: raw.status,
                body,
            }
        } else {
            ApiError::Decode(body)
        });
    };
    let code = v
        .pointer("/errors/0/extensions/code")
        .or_else(|| v.get("error_code"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let message = v
        .pointer("/errors/0/message")
        .or_else(|| v.get("error_message"))
        .and_then(Value::as_str)
        .map(str::to_string);
    match code.as_str() {
        "DAILY_LIMIT_EXCEEDED" => return Err(ApiError::DailyLimit),
        "COMPLEXITY_BUDGET_EXHAUSTED"
        | "RATE_LIMIT_EXCEEDED"
        | "maxConcurrencyExceeded"
        | "IP_RATE_LIMIT_EXCEEDED" => {
            return Err(ApiError::RateLimited(retry_after(Some(&v))));
        }
        "NOT_AUTHENTICATED" | "UserUnauthorizedException" => return Err(ApiError::Unauthorized),
        _ => {}
    }
    if let Some(message) = message {
        return Err(ApiError::GraphQl(if code.is_empty() {
            message
        } else {
            format!("{message} ({code})")
        }));
    }
    if raw.status >= 400 {
        return Err(ApiError::Http {
            status: raw.status,
            body: v.to_string().chars().take(300).collect(),
        });
    }
    v.get("data")
        .cloned()
        .ok_or_else(|| ApiError::Decode("response has no data".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    fn client(t: ScriptedTransport) -> (Client, Arc<ScriptedTransport>) {
        let t = Arc::new(t);
        (
            Client::new(t.clone(), Arc::new(StaticToken("t".into())), Arc::new(())),
            t,
        )
    }

    #[test]
    fn returns_data() {
        let (c, _) = client(ScriptedTransport::new().on("me", r#"{"data":{"me":{"id":"1"}}}"#));
        let data = block_on(c.query("me", "{ me { id } }", json!({}))).unwrap();
        assert_eq!(data["me"]["id"], "1");
    }

    #[test]
    fn retries_after_rate_limit_then_succeeds() {
        let t = ScriptedTransport::new()
            .on_times("me", 2, 429, vec![("Retry-After".into(), "3".into())], "{}")
            .on("me", r#"{"data":{"ok":true}}"#);
        let (c, t) = client(t);
        let data = block_on(c.query("me", "{ me { id } }", json!({}))).unwrap();
        assert_eq!(data["ok"], true);
        assert_eq!(t.requests.lock().len(), 3);
    }

    #[test]
    fn daily_limit_is_not_retried() {
        let body = r#"{"errors":[{"message":"Daily limit exceeded","extensions":{"code":"DAILY_LIMIT_EXCEEDED"}}]}"#;
        let (c, t) = client(ScriptedTransport::new().on("me", body));
        let err = block_on(c.query("me", "{ me { id } }", json!({}))).unwrap_err();
        assert!(matches!(err, ApiError::DailyLimit));
        assert_eq!(t.requests.lock().len(), 1);
    }

    #[test]
    fn complexity_error_waits_for_reset() {
        let body = r#"{"errors":[{"message":"budget","extensions":{"code":"COMPLEXITY_BUDGET_EXHAUSTED","retry_in_seconds":7}}]}"#;
        let raw = RawResponse {
            status: 200,
            headers: vec![],
            body: body.as_bytes().to_vec(),
        };
        let err = interpret(&raw, serde_json::from_str(body).ok()).unwrap_err();
        assert!(matches!(err, ApiError::RateLimited(d) if d == Duration::from_secs(7)));
    }

    #[test]
    fn unauthorized_is_reported() {
        let body = r#"{"errors":[{"message":"Not authenticated","extensions":{"code":"NOT_AUTHENTICATED"}}]}"#;
        let (c, _) = client(ScriptedTransport::new().on("me", body));
        assert!(matches!(
            block_on(c.query("me", "{ me { id } }", json!({}))),
            Err(ApiError::Unauthorized)
        ));
    }

    #[test]
    fn every_request_is_reported_to_the_observer() {
        struct Count(parking_lot::Mutex<Vec<CallRecord>>);
        impl CallObserver for Count {
            fn on_call(&self, r: &CallRecord) {
                self.0.lock().push(r.clone());
            }
        }
        let t = Arc::new(
            ScriptedTransport::new()
                .on_times("me", 1, 500, vec![], "oops")
                .on("me", r#"{"data":{"complexity":{"query":32,"after":99}}}"#),
        );
        let seen = Arc::new(Count(Default::default()));
        let c = Client::new(t, Arc::new(StaticToken("t".into())), seen.clone());
        block_on(c.query("me", "{ me { id } }", json!({}))).unwrap();
        let calls = seen.0.lock();
        assert_eq!(calls.len(), 2, "the failed attempt counts as a call too");
        assert_eq!(calls[1].complexity, Some(32));
    }
}
