//! Provider-neutral REST transport. Callers supply every URL, HTTP method, JSON
//! body template and response JSON path; this crate does not assume vendor routes.
//! Secrets are only held in request headers and are never included in error text.
use futures_util::StreamExt;
use reqwest::{
    header::{HeaderMap, HeaderName, HeaderValue, AUTHORIZATION},
    Client, Method, StatusCode,
};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::time::sleep;

#[derive(Debug)]
pub enum AiError {
    Http(String),
    Status(StatusCode),
    Json(String),
    Cancelled,
    Limit,
    Missing(&'static str),
    Timeout,
}
impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Http(_) => write!(f, "HTTP transport error"),
            Self::Status(s) => write!(f, "HTTP status {s}"),
            Self::Json(_) => write!(f, "invalid JSON response"),
            Self::Cancelled => write!(f, "operation cancelled"),
            Self::Limit => write!(f, "response exceeds configured byte limit"),
            Self::Missing(k) => write!(f, "missing response field: {k}"),
            Self::Timeout => write!(f, "operation timed out"),
        }
    }
}
impl std::error::Error for AiError {}

/// Header-based credentials are intentionally generic (e.g. caller-configured
/// `Authorization: Bearer ...`); never place secrets in URLs, templates or logs.
#[derive(Clone)]
pub struct ProviderConfig {
    pub base_url: String,
    pub headers: HeaderMap,
    pub timeout: Duration,
    pub max_response_bytes: usize,
}
impl ProviderConfig {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            headers: HeaderMap::new(),
            timeout: Duration::from_secs(45),
            max_response_bytes: 64 * 1024 * 1024,
        }
    }
    pub fn bearer(mut self, token: &str) -> Result<Self, AiError> {
        let mut v = HeaderValue::from_str(&format!("Bearer {token}"))
            .map_err(|_| AiError::Http("invalid header".into()))?;
        v.set_sensitive(true);
        self.headers.insert(AUTHORIZATION, v);
        Ok(self)
    }
    pub fn header(mut self, name: &str, value: &str) -> Result<Self, AiError> {
        let n = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| AiError::Http("invalid header".into()))?;
        let mut v =
            HeaderValue::from_str(value).map_err(|_| AiError::Http("invalid header".into()))?;
        v.set_sensitive(true);
        self.headers.insert(n, v);
        Ok(self)
    }
}
#[derive(Clone)]
pub struct AiClient {
    config: ProviderConfig,
    http: Client,
}
impl AiClient {
    pub fn new(config: ProviderConfig) -> Result<Self, AiError> {
        let http = Client::builder()
            .timeout(config.timeout)
            .build()
            .map_err(|_| AiError::Http("client construction failed".into()))?;
        Ok(Self { config, http })
    }
    fn url(&self, path: &str) -> String {
        if path.starts_with("https://") || path.starts_with("http://") {
            path.to_owned()
        } else {
            format!(
                "{}/{}",
                self.config.base_url.trim_end_matches('/'),
                path.trim_start_matches('/')
            )
        }
    }
    async fn request_json(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, AiError> {
        let mut req =
            self.http.request(method, self.url(path)).headers(self.config.headers.clone());
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().await.map_err(|_| AiError::Http("request failed".into()))?;
        if !resp.status().is_success() {
            return Err(AiError::Status(resp.status()));
        }
        if resp.content_length().is_some_and(|n| n > self.config.max_response_bytes as u64) {
            return Err(AiError::Limit);
        }
        let mut stream = resp.bytes_stream();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|_| AiError::Http("response read failed".into()))?;
            if bytes.len().saturating_add(chunk.len()) > self.config.max_response_bytes {
                return Err(AiError::Limit);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| AiError::Json("invalid response JSON".into()))
    }
    /// Performs a caller-defined harmless test request. The result is parsed JSON,
    /// allowing the caller to validate a response path or expected marker.
    pub async fn test_connection(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, AiError> {
        self.request_json(method, path, body).await
    }
    /// Same connection check with an elapsed-time measurement suitable for status UI.
    pub async fn test_connection_timed(
        &self,
        method: Method,
        path: &str,
        body: Option<&Value>,
    ) -> Result<(Value, Duration), AiError> {
        let started = Instant::now();
        let response = self.request_json(method, path, body).await?;
        Ok((response, started.elapsed()))
    }
    /// Substitutes exact `${name}` markers recursively in strings; values may be
    /// arbitrary JSON. No endpoint or schema is presumed by this helper.
    pub fn render_template(template: &Value, vars: &serde_json::Map<String, Value>) -> Value {
        match template {
            Value::String(s) => {
                let mut out = s.clone();
                for (k, v) in vars {
                    out = out.replace(
                        &format!("${{{k}}}"),
                        &match v {
                            Value::String(s) => s.clone(),
                            _ => v.to_string(),
                        },
                    );
                }
                Value::String(out)
            }
            Value::Array(a) => {
                Value::Array(a.iter().map(|x| Self::render_template(x, vars)).collect())
            }
            Value::Object(m) => Value::Object(
                m.iter().map(|(k, v)| (k.clone(), Self::render_template(v, vars))).collect(),
            ),
            v => v.clone(),
        }
    }
    /// Generic job submission using an explicit method/path/body template. Caller
    /// specifies the JSON path containing the returned job id.
    pub async fn submit_job(
        &self,
        method: Method,
        path: &str,
        body_template: &Value,
        vars: &serde_json::Map<String, Value>,
        id_path: &str,
    ) -> Result<String, AiError> {
        let body = Self::render_template(body_template, vars);
        let r = self.request_json(method, path, Some(&body)).await?;
        json_path(&r, id_path)
            .and_then(|v| v.as_str().map(str::to_owned))
            .ok_or(AiError::Missing("job id"))
    }
    /// Polls with caller-defined path template and completion/error JSON paths.
    /// `cancel` can be flipped from another task/thread; timeout and poll interval
    /// are caller-controlled. Poll results are returned on completion.
    #[allow(clippy::too_many_arguments)]
    pub async fn poll_job(
        &self,
        path_template: &str,
        id: &str,
        done_path: &str,
        error_path: Option<&str>,
        interval: Duration,
        timeout: Duration,
        cancel: &Cancellation,
    ) -> Result<Value, AiError> {
        let end = tokio::time::Instant::now() + timeout;
        let mut vars = serde_json::Map::new();
        vars.insert("job_id".into(), Value::String(id.into()));
        let path = Self::render_template(&Value::String(path_template.into()), &vars)
            .as_str()
            .unwrap()
            .to_owned();
        loop {
            if cancel.is_cancelled() {
                return Err(AiError::Cancelled);
            }
            if tokio::time::Instant::now() >= end {
                return Err(AiError::Timeout);
            }
            let v = self.request_json(Method::GET, &path, None).await?;
            if error_path
                .and_then(|p| json_path(&v, p))
                .is_some_and(|e| !e.is_null() && e != false && e != "")
            {
                return Err(AiError::Status(StatusCode::UNPROCESSABLE_ENTITY));
            }
            if json_path(&v, done_path)
                .is_some_and(|x| x == true || x == "succeeded" || x == "completed")
            {
                return Ok(v);
            }
            tokio::select! {_ = sleep(interval)=>{},_ = cancel.wait()=>return Err(AiError::Cancelled)}
        }
    }
    /// Streams a caller-provided download URL to a bounded in-memory buffer.
    /// Progress reports (bytes_received, optional_content_length); cancellation is
    /// observed between chunks and while awaiting the next chunk.
    pub async fn download(
        &self,
        url: &str,
        cancel: &Cancellation,
        mut progress: impl FnMut(u64, Option<u64>),
    ) -> Result<Vec<u8>, AiError> {
        let target = self.url(url);
        let mut req = self.http.get(&target);
        if same_origin(&target, &self.config.base_url) {
            req = req.headers(self.config.headers.clone());
        }
        let mut r =
            req.send().await.map_err(|_| AiError::Http("download request failed".into()))?;
        if !r.status().is_success() {
            return Err(AiError::Status(r.status()));
        }
        let total = r.content_length();
        if total.is_some_and(|n| n > self.config.max_response_bytes as u64) {
            return Err(AiError::Limit);
        }
        let mut out = Vec::new();
        loop {
            let chunk = tokio::select! {_ = cancel.wait()=>return Err(AiError::Cancelled),c=r.chunk()=>c.map_err(|_|AiError::Http("download read failed".into()))?};
            match chunk {
                Some(c) => {
                    if out.len().saturating_add(c.len()) > self.config.max_response_bytes {
                        return Err(AiError::Limit);
                    }
                    out.extend_from_slice(&c);
                    progress(out.len() as u64, total)
                }
                None => break,
            }
        }
        Ok(out)
    }
}
fn same_origin(a: &str, b: &str) -> bool {
    match (reqwest::Url::parse(a), reqwest::Url::parse(b)) {
        (Ok(a), Ok(b)) => {
            a.scheme() == b.scheme()
                && a.host_str() == b.host_str()
                && a.port_or_known_default() == b.port_or_known_default()
        }
        _ => false,
    }
}
fn json_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = v;
    for part in path.split('.').filter(|s| !s.is_empty()) {
        cur = cur.get(part)?;
    }
    Some(cur)
}
#[derive(Clone, Default)]
pub struct Cancellation(Arc<AtomicBool>);
impl Cancellation {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst)
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    async fn wait(&self) {
        while !self.is_cancelled() {
            sleep(Duration::from_millis(20)).await;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn template_and_paths() {
        let t = json!({"prompt":"${text}","n":3});
        let vars = serde_json::Map::from_iter([("text".into(), json!("hello"))]);
        assert_eq!(AiClient::render_template(&t, &vars), json!({"prompt":"hello","n":3}));
        assert_eq!(json_path(&json!({"a":{"b":true}}), "a.b"), Some(&Value::Bool(true)));
    }
    #[tokio::test]
    async fn cancellation_flag() {
        let c = Cancellation::default();
        c.cancel();
        assert!(c.is_cancelled());
    }
}
