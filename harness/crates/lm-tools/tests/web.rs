use std::time::Duration;

use lm_tools::{Registry, ToolCtx, ToolOutput};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn ctx(searxng: &str) -> ToolCtx {
    ToolCtx {
        workspace: std::env::temp_dir(),
        cancel: CancellationToken::new(),
        max_output_chars: 100_000,
        shell_timeout: Duration::from_secs(5),
        searxng_url: searxng.to_string(),
        search_interval: Duration::from_millis(5),
        search_retry_wait: Duration::from_millis(5),
    }
}

async fn run(name: &str, args: Value, ctx: &ToolCtx) -> ToolOutput {
    let reg = Registry::standard(&[name.to_string()]);
    reg.get(name).expect("registered").call(args, ctx).await
}

#[tokio::test]
async fn web_search_formats_searxng_results() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .and(query_param("q", "rust async"))
        .and(query_param("format", "json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
            {"title": "One", "url": "https://a.test/1", "content": "first snippet"},
            {"title": "Two", "url": "https://a.test/2", "content": "second snippet"},
            {"title": "Three", "url": "https://a.test/3", "content": "third snippet"},
        ]})))
        .mount(&server)
        .await;
    let c = ctx(&server.uri());
    let r = run("web_search", json!({"query": "rust async", "count": 2}), &c).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(
        r.content,
        "1. One — https://a.test/1\n   first snippet\n2. Two — https://a.test/2\n   second snippet"
    );
    let r = run("web_search", json!({"query": "rust async"}), &c).await;
    assert!(r.content.contains("3. Three"), "{}", r.content);
}

#[tokio::test]
async fn web_search_http_error_names_searxng() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(r.is_error);
    assert!(
        r.content.contains("SearXNG") && r.content.contains("503"),
        "{}",
        r.content
    );
}

#[tokio::test]
async fn web_fetch_strips_html_and_caps() {
    let server = MockServer::start().await;
    let html = format!(
        "<html><body><h1>Title</h1><script>evil()</script><p>{}</p></body></html>",
        "word ".repeat(2000)
    );
    Mock::given(method("GET"))
        .and(path("/page"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(html, "text/html; charset=utf-8"))
        .mount(&server)
        .await;
    let mut c = ctx("");
    c.max_output_chars = 500;
    let r = run(
        "web_fetch",
        json!({"url": format!("{}/page", server.uri())}),
        &c,
    )
    .await;
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.contains("Title"));
    assert!(
        !r.content.contains("<h1>") && !r.content.contains("evil()"),
        "{}",
        r.content
    );
    assert!(r.content.contains("chars omitted"));
    assert!(r.content.chars().count() < 600);
}

#[tokio::test]
async fn web_fetch_passes_plain_text_and_json() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/j"))
        .respond_with(ResponseTemplate::new(200).set_body_raw("{\"a\":1}", "application/json"))
        .mount(&server)
        .await;
    let r = run(
        "web_fetch",
        json!({"url": format!("{}/j", server.uri())}),
        &ctx(""),
    )
    .await;
    assert_eq!(r.content, "{\"a\":1}");
}

#[tokio::test]
async fn web_fetch_rejects_binary_content_type() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(vec![0u8; 10], "application/pdf"))
        .mount(&server)
        .await;
    let r = run("web_fetch", json!({"url": server.uri()}), &ctx("")).await;
    assert!(r.is_error);
    assert!(r.content.contains("application/pdf"), "{}", r.content);
}

#[tokio::test]
async fn web_fetch_rejects_non_http_and_oversize() {
    let c = ctx("");
    let r = run("web_fetch", json!({"url": "file:///etc/passwd"}), &c).await;
    assert!(r.is_error);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(vec![b'a'; 2 * 1024 * 1024 + 10], "text/plain"),
        )
        .mount(&server)
        .await;
    let r = run("web_fetch", json!({"url": server.uri()}), &c).await;
    assert!(r.is_error);
    assert!(r.content.contains("2 MB"), "{}", r.content);
}

#[tokio::test]
async fn web_fetch_passes_json_and_xml_subtypes() {
    let server = MockServer::start().await;
    for (p, mime) in [
        ("/rss", "application/rss+xml; charset=utf-8"),
        ("/ld", "application/ld+json"),
        ("/x", "application/xml"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(200).set_body_raw("body-ok", mime))
            .mount(&server)
            .await;
        let r = run(
            "web_fetch",
            json!({"url": format!("{}{p}", server.uri())}),
            &ctx(""),
        )
        .await;
        assert!(
            !r.is_error && r.content == "body-ok",
            "{mime}: {}",
            r.content
        );
    }
}

const BACKEND_TAIL: &str = "The search service may be rate-limited; try again later, or use web_fetch on a URL you already know.";

async fn attempts(server: &MockServer) -> usize {
    server.received_requests().await.unwrap().len()
}

#[tokio::test]
async fn empty_results_with_unresponsive_engines_is_a_backend_failure() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [],
            "unresponsive_engines": [["duckduckgo", "CAPTCHA"], ["brave", "timeout"]]
        })))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(r.is_error, "{}", r.content);
    assert_eq!(
        r.content,
        format!(
            "search backend failure: no results, and these engines did not respond: duckduckgo (CAPTCHA), brave (timeout). {BACKEND_TAIL}"
        )
    );
    assert_eq!(r.meta["backend_failure"], true);
    assert_eq!(r.meta["attempts"], 2);
    assert_eq!(r.meta["results"], 0);
    assert_eq!(
        r.meta["unresponsive"],
        json!([["duckduckgo", "CAPTCHA"], ["brave", "timeout"]])
    );
    assert_eq!(attempts(&server).await, 2);
}

#[tokio::test]
async fn retry_that_succeeds_returns_results() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [], "unresponsive_engines": [["brave", "timeout"]]
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": [
            {"title": "One", "url": "https://a.test/1", "content": "snippet"}
        ]})))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(!r.is_error, "{}", r.content);
    assert!(r.content.contains("1. One"), "{}", r.content);
    assert_eq!(r.meta["backend_failure"], false);
    assert_eq!(r.meta["attempts"], 2);
    assert_eq!(r.meta["results"], 1);
    assert_eq!(attempts(&server).await, 2);
}

#[tokio::test]
async fn empty_results_without_unresponsive_engines_is_plain_no_results() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [], "unresponsive_engines": []
        })))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.content, "no results");
    assert_eq!(r.meta["backend_failure"], false);
    assert_eq!(r.meta["attempts"], 1);
    assert_eq!(r.meta["results"], 0);
    assert_eq!(r.meta["unresponsive"], json!([]));
    assert_eq!(attempts(&server).await, 1);
}

#[tokio::test]
async fn partial_engine_failure_with_results_is_ok() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "results": [{"title": "One", "url": "https://a.test/1", "content": "s"}],
            "unresponsive_engines": [["brave", "timeout"]]
        })))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(!r.is_error, "{}", r.content);
    assert_eq!(r.meta["backend_failure"], false);
    assert_eq!(r.meta["attempts"], 1);
    assert_eq!(r.meta["unresponsive"], json!([["brave", "timeout"]]));
    assert_eq!(attempts(&server).await, 1);
}

#[tokio::test]
async fn http_429_is_a_backend_failure() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(r.is_error);
    assert!(
        r.content.starts_with("search backend failure: ")
            && r.content.contains("429")
            && r.content.ends_with(BACKEND_TAIL),
        "{}",
        r.content
    );
    assert_eq!(r.meta["backend_failure"], true);
    assert_eq!(r.meta["attempts"], 2);
    assert_eq!(attempts(&server).await, 2);
}

#[tokio::test]
async fn connection_error_is_a_backend_failure() {
    let r = run(
        "web_search",
        json!({"query": "x"}),
        &ctx("http://127.0.0.1:1"),
    )
    .await;
    assert!(r.is_error);
    assert!(
        r.content.starts_with("search backend failure: "),
        "{}",
        r.content
    );
    assert_eq!(r.meta["backend_failure"], true);
    assert_eq!(r.meta["attempts"], 2);
}

#[tokio::test]
async fn http_404_and_invalid_json_are_not_retried() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(r.is_error && r.content.contains("404"), "{}", r.content);
    assert_eq!(r.meta["backend_failure"], true);
    assert_eq!(r.meta["attempts"], 1);
    assert_eq!(attempts(&server).await, 1);

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not json"))
        .mount(&server)
        .await;
    let r = run("web_search", json!({"query": "x"}), &ctx(&server.uri())).await;
    assert!(
        r.is_error && r.content.contains("invalid JSON"),
        "{}",
        r.content
    );
    assert_eq!(r.meta["backend_failure"], true);
    assert_eq!(attempts(&server).await, 1);
}

#[tokio::test]
async fn searches_are_spaced_by_the_interval() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"results": []})))
        .mount(&server)
        .await;
    let mut c = ctx(&server.uri());
    c.search_interval = Duration::from_millis(150);
    let reg = Registry::standard(&["web_search".to_string()]);
    let tool = reg.get("web_search").unwrap();
    let start = std::time::Instant::now();
    for _ in 0..3 {
        tool.call(json!({"query": "x"}), &c).await;
    }
    // The first request is immediate; the next two each wait out the interval.
    assert!(
        start.elapsed() >= Duration::from_millis(300),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(attempts(&server).await, 3);
}
