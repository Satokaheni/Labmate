use std::time::{Duration, Instant};

use futures_util::StreamExt;
use lm_model::ToolSpec;
use serde_json::{Value, json};

use crate::{Tool, ToolCtx, ToolOutput, cap, opt_uint_arg, str_arg};

const FETCH_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_BODY: usize = 2 * 1024 * 1024;
const HTML_WIDTH: usize = 100;

/// `web_search`. Keeps the time of its last request so requests are spaced across a run.
pub struct WebSearch {
    last_request: tokio::sync::Mutex<Option<Instant>>,
}

impl WebSearch {
    pub fn new() -> Self {
        Self {
            last_request: tokio::sync::Mutex::new(None),
        }
    }
}

impl Default for WebSearch {
    fn default() -> Self {
        Self::new()
    }
}

const BACKEND_HINT: &str = "The search service may be rate-limited; try again later, or use web_fetch on a URL you already know.";

/// One SearXNG request: its JSON body, or why it failed and whether a retry may help.
enum Attempt {
    Body(Value),
    Failed { detail: String, retry: bool },
}

async fn search_once(url: &str, query: &str) -> Attempt {
    let resp = match reqwest::Client::new()
        .get(url)
        .query(&[("q", query), ("format", "json")])
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return Attempt::Failed {
                detail: format!("SearXNG request failed: {e}"),
                retry: true,
            };
        }
    };
    let status = resp.status();
    if !status.is_success() {
        return Attempt::Failed {
            detail: format!("SearXNG returned HTTP {status}"),
            retry: status.as_u16() == 429 || status.is_server_error(),
        };
    }
    match resp.json::<Value>().await {
        Ok(b) => Attempt::Body(b),
        Err(e) => Attempt::Failed {
            detail: format!("SearXNG returned invalid JSON: {e}"),
            retry: false,
        },
    }
}

/// `[[engine, reason], ...]` from SearXNG's `unresponsive_engines`.
fn unresponsive_engines(body: &Value) -> Vec<(String, String)> {
    body.get("unresponsive_engines")
        .and_then(Value::as_array)
        .map(|es| {
            es.iter()
                .filter_map(|e| {
                    let pair = e.as_array()?;
                    let name = pair.first()?.as_str()?;
                    let reason = pair.get(1).and_then(Value::as_str).unwrap_or("");
                    Some((name.to_string(), reason.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn search_meta(
    backend_failure: bool,
    shown: usize,
    unresponsive: &[(String, String)],
    attempts: u32,
) -> Value {
    json!({
        "backend_failure": backend_failure,
        "results": shown,
        "unresponsive": unresponsive.iter().map(|(e, r)| json!([e, r])).collect::<Vec<_>>(),
        "attempts": attempts,
    })
}

fn backend_failure(detail: &str, unresponsive: &[(String, String)], attempts: u32) -> ToolOutput {
    ToolOutput::err(format!("search backend failure: {detail}. {BACKEND_HINT}"))
        .with_meta(search_meta(true, 0, unresponsive, attempts))
}

#[async_trait::async_trait]
impl Tool for WebSearch {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "web_search".into(),
            description: "Search the web through SearXNG. Returns numbered results with title, URL and snippet."
                .into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Search query"},
                    "count": {"type": "integer", "description": "Number of results (default 5, max 10)"}
                },
                "required": ["query"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let query = match str_arg(&args, "query") {
            Ok(q) => q,
            Err(e) => return ToolOutput::err(e),
        };
        let count = match opt_uint_arg(&args, "count") {
            Ok(c) => c.unwrap_or(5).clamp(1, 10),
            Err(e) => return ToolOutput::err(e),
        };
        if ctx.searxng_url.is_empty() {
            return ToolOutput::err("web_search is not configured: no SearXNG URL");
        }
        let url = format!("{}/search", ctx.searxng_url.trim_end_matches('/'));
        let mut attempts = 0u32;
        loop {
            // Wait out the interval since the last request; the lock keeps callers in line.
            {
                let mut last = self.last_request.lock().await;
                if let Some(t) = *last {
                    let wait = ctx.search_interval.saturating_sub(t.elapsed());
                    if !wait.is_zero() {
                        tokio::select! {
                            _ = tokio::time::sleep(wait) => {}
                            _ = ctx.cancel.cancelled() => return ToolOutput::err("cancelled"),
                        }
                    }
                }
                *last = Some(Instant::now());
            }
            attempts += 1;
            let attempt = tokio::select! {
                a = search_once(&url, &query) => a,
                _ = ctx.cancel.cancelled() => return ToolOutput::err("cancelled"),
            };
            let (detail, unresponsive, retry) = match attempt {
                Attempt::Failed { detail, retry } => (detail, Vec::new(), retry),
                Attempt::Body(body) => {
                    let unresponsive = unresponsive_engines(&body);
                    let lines: Vec<String> = body
                        .get("results")
                        .and_then(Value::as_array)
                        .map(|rs| {
                            rs.iter()
                                .take(count)
                                .enumerate()
                                .map(|(i, r)| {
                                    let s = |k: &str| {
                                        r.get(k).and_then(Value::as_str).unwrap_or("").trim()
                                    };
                                    format!(
                                        "{}. {} — {}\n   {}",
                                        i + 1,
                                        s("title"),
                                        s("url"),
                                        s("content")
                                    )
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if !lines.is_empty() {
                        let meta = search_meta(false, lines.len(), &unresponsive, attempts);
                        return ToolOutput::ok(cap(&lines.join("\n"), ctx.max_output_chars))
                            .with_meta(meta);
                    }
                    if unresponsive.is_empty() {
                        return ToolOutput::ok("no results").with_meta(search_meta(
                            false,
                            0,
                            &unresponsive,
                            attempts,
                        ));
                    }
                    let engines: Vec<String> = unresponsive
                        .iter()
                        .map(|(e, r)| format!("{e} ({r})"))
                        .collect();
                    (
                        format!(
                            "no results, and these engines did not respond: {}",
                            engines.join(", ")
                        ),
                        unresponsive,
                        true,
                    )
                }
            };
            if !retry || attempts >= 2 {
                return backend_failure(&detail, &unresponsive, attempts);
            }
            tokio::select! {
                _ = tokio::time::sleep(ctx.search_retry_wait) => {}
                _ = ctx.cancel.cancelled() => return ToolOutput::err("cancelled"),
            }
        }
    }
}

pub struct WebFetch;

async fn fetch(url: &str) -> Result<String, String> {
    let resp = reqwest::Client::new()
        .get(url)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| format!("fetch failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("fetch failed: HTTP {status}"));
    }
    let ctype = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let is_html = ctype == "text/html" || ctype == "application/xhtml+xml";
    let subtype = ctype.split('/').nth(1).unwrap_or("");
    let is_structured = ctype.starts_with("application/")
        && (["json", "xml"].contains(&subtype)
            || subtype.ends_with("+json")
            || subtype.ends_with("+xml"));
    let is_text = ctype.starts_with("text/") || is_structured;
    if !is_html && !is_text {
        let shown = if ctype.is_empty() { "unknown" } else { &ctype };
        return Err(format!("unsupported content type: {shown}"));
    }
    let mut body: Vec<u8> = Vec::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("fetch failed while reading body: {e}"))?;
        if body.len() + chunk.len() > MAX_BODY {
            return Err("response body exceeds the 2 MB limit".to_string());
        }
        body.extend_from_slice(&chunk);
    }
    if is_html {
        html2text::from_read(&body[..], HTML_WIDTH).map_err(|e| format!("cannot render HTML: {e}"))
    } else {
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

#[async_trait::async_trait]
impl Tool for WebFetch {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "web_fetch".into(),
            description:
                "Fetch an http(s) URL and return its text. HTML is converted to plain text; \
                          non-text content types are refused."
                    .into(),
            parameters: json!({
                "type": "object",
                "properties": {"url": {"type": "string", "description": "http or https URL"}},
                "required": ["url"]
            }),
        }
    }

    async fn call(&self, args: Value, ctx: &ToolCtx) -> ToolOutput {
        let url = match str_arg(&args, "url") {
            Ok(u) => u,
            Err(e) => return ToolOutput::err(e),
        };
        let lower = url.to_ascii_lowercase();
        if !(lower.starts_with("http://") || lower.starts_with("https://")) {
            return ToolOutput::err("only http and https URLs are supported");
        }
        tokio::select! {
            r = fetch(&url) => match r {
                Ok(t) => ToolOutput::ok(cap(&t, ctx.max_output_chars)),
                Err(e) => ToolOutput::err(e),
            },
            _ = ctx.cancel.cancelled() => ToolOutput::err("cancelled"),
        }
    }
}
