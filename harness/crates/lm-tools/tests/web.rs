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
