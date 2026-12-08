use std::path::Path;

use lm_core::guards::{answer_urls, command_verifies, file_mentions, is_research_goal};
use regex::Regex;

use lm_core::config::GuardConfig;
use lm_core::guards::{Guards, Verdict};
use lm_tools::ToolOutput;
use serde_json::{Value, json};

fn guards(cfg: GuardConfig) -> Guards {
    Guards::new(&cfg, "goal", Path::new("/tmp/ws"))
}

fn write(g: &mut Guards, path: &str) {
    let out = ToolOutput::ok("wrote");
    g.observe(
        "c",
        "write_file",
        &json!({"path": path, "content": "x"}),
        &out,
    );
}

fn tests_run(g: &mut Guards, passed: bool) {
    let out = ToolOutput::ok("ran").with_meta(json!({"passed": passed, "exit_code": 0}));
    g.observe("c", "run_tests", &json!({}), &out);
}

fn shell(g: &mut Guards, command: &str, exit_code: Value) {
    let out = ToolOutput::ok("out").with_meta(json!({"exit_code": exit_code, "timed_out": false}));
    g.observe("c", "shell", &json!({"command": command}), &out);
}

fn refused(v: &Verdict) -> bool {
    matches!(v, Verdict::Refuse { .. })
}

#[test]
fn edit_then_passing_run_tests_allows_finish() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    tests_run(&mut g, true);
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn edit_then_shell_python_naming_file_allows_finish() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "ab_buggy.py");
    shell(
        &mut g,
        "python3 - <<'EOF'\nfrom ab_buggy import average\nEOF",
        json!(0),
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn edit_then_cat_does_not_verify() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "ab_buggy.py");
    shell(&mut g, "cat ab_buggy.py", json!(0));
    assert!(refused(&g.check_finish("done")));
}

#[test]
fn edit_after_verification_needs_new_verification() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    tests_run(&mut g, true);
    write(&mut g, "a.py");
    assert!(refused(&g.check_finish("done")));
    tests_run(&mut g, true);
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn non_code_edit_needs_no_verification() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "skeleton.tex");
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn failing_run_tests_does_not_verify() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    tests_run(&mut g, false);
    assert!(refused(&g.check_finish("done")));
}

#[test]
fn disabled_guards_always_allow() {
    let mut g = guards(GuardConfig {
        enabled: false,
        ..GuardConfig::default()
    });
    write(&mut g, "a.py");
    assert!(
        g.observe(
            "c",
            "write_file",
            &json!({"path": "b.py"}),
            &ToolOutput::ok("")
        )
        .is_none()
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn verification_switch_off_allows() {
    let mut g = guards(GuardConfig {
        verification: false,
        ..GuardConfig::default()
    });
    write(&mut g, "a.py");
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn refusal_message_and_block_at_max_refusals() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    write(&mut g, "src/b.rs");
    let Verdict::Refuse { guard, message } = g.check_finish("x") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "verification");
    assert_eq!(
        message,
        "Not finished: you edited a.py, src/b.rs, but no test run or run of the edited code has passed since the last edit. Run the tests (run_tests) or run the edited code, then finish. A command whose exit code a pipe, ';', '||' or '&' could hide does not count. If it cannot be verified, finish again and say so; it will be refused 1 more time, then the run ends as blocked."
    );
    let Verdict::Refuse { message, .. } = g.check_finish("x") else {
        panic!("expected refuse");
    };
    assert!(
        message.ends_with("finish again and say so; the run will then end as blocked."),
        "{message}"
    );
    let Verdict::Block { guard, reason } = g.check_finish("x") else {
        panic!("expected block");
    };
    assert_eq!(guard, "verification");
    assert_eq!(reason, "code edits never verified: a.py, src/b.rs");
}

#[test]
fn failed_edits_and_failed_shell_do_not_count() {
    let mut g = guards(GuardConfig::default());
    g.observe(
        "c",
        "write_file",
        &json!({"path": "a.py"}),
        &ToolOutput::err("no"),
    );
    assert_eq!(g.check_finish("x"), Verdict::Allow);
    write(&mut g, "a.py");
    shell(&mut g, "python3 a.py", json!(1));
    shell(&mut g, "python3 a.py", Value::Null);
    assert!(refused(&g.check_finish("x")));
    shell(&mut g, "pytest -q", json!(0));
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn stem_must_be_a_whole_word() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "ab.py");
    shell(&mut g, "python3 -c 'import cab'", json!(0));
    assert!(refused(&g.check_finish("x")));
}

fn goal(name: &str, ws: &Path) -> String {
    let toml: toml::Value = toml::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bench/labbench/goals.toml"
        ))
        .unwrap(),
    )
    .unwrap();
    toml["goals"][name]["prompt"]
        .as_str()
        .unwrap()
        .replace("{ws}", &ws.display().to_string())
}

fn patterns() -> Vec<Regex> {
    GuardConfig::default()
        .research_patterns
        .iter()
        .map(|p| Regex::new(p).unwrap())
        .collect()
}

fn search(g: &mut Guards, content: &str) {
    g.observe(
        "c",
        "web_search",
        &json!({"query": "q"}),
        &ToolOutput::ok(content),
    );
}

fn fetch(g: &mut Guards, url: &str) {
    g.observe(
        "c",
        "web_fetch",
        &json!({"url": url}),
        &ToolOutput::ok("page"),
    );
}

#[test]
fn research_guards_ignore_g3_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let g3 = goal("g3", dir.path());
    assert!(!is_research_goal(&g3, &patterns()));
    let m = file_mentions(&g3);
    assert_eq!(m.len(), 1, "{m:?}");
    assert!(m[0].ends_with("skeleton.tex"), "{m:?}");
}

#[test]
fn g2_prompt_is_research() {
    let dir = tempfile::tempdir().unwrap();
    assert!(is_research_goal(&goal("g2", dir.path()), &patterns()));
}

#[test]
fn code_goal_is_not_research() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!is_research_goal(&goal("g1", dir.path()), &patterns()));
}

#[test]
fn missing_deliverable_is_refused_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = Guards::new(&GuardConfig::default(), &goal("g3", dir.path()), dir.path());
    let Verdict::Refuse { guard, message } = g.check_finish("done") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "deliverable");
    assert!(message.starts_with("Not finished: the goal asks for "));
    assert!(message.contains("skeleton.tex, which does not exist yet (or is empty). Write it, or explain in your answer why not, then finish."));
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn written_deliverable_allows_finish() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = Guards::new(&GuardConfig::default(), &goal("g3", dir.path()), dir.path());
    std::fs::write(dir.path().join("skeleton.tex"), "\\documentclass{article}").unwrap();
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn empty_deliverable_is_refused_and_existing_one_is_not_expected() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("old.md"), "x").unwrap();
    let mut g = Guards::new(
        &GuardConfig::default(),
        "update old.md and new.md",
        dir.path(),
    );
    std::fs::write(dir.path().join("new.md"), "").unwrap();
    assert!(refused(&g.check_finish("x")));
    let mut g = Guards::new(&GuardConfig::default(), "update old.md", dir.path());
    std::fs::remove_file(dir.path().join("old.md")).unwrap();
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn research_without_fetch_is_refused_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = Guards::new(&GuardConfig::default(), &goal("g2", dir.path()), dir.path());
    let Verdict::Refuse { guard, message } = g.check_finish("answer") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "research");
    assert_eq!(
        message,
        "Not finished: this is a research question, but no source was fetched. Search for and read sources before answering, or say in your answer why none are needed."
    );
    // No source was read, so citations has nothing to ask for.
    assert_eq!(g.check_finish("answer"), Verdict::Allow);
}

#[test]
fn empty_search_does_not_count_as_a_source() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    search(&mut g, "no results");
    let Verdict::Refuse { guard, .. } = g.check_finish("a") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "research");
}

#[test]
fn citations_count_only_seen_urls() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    search(
        &mut g,
        "1. Paper — https://arxiv.org/abs/2306.05685\n   snippet",
    );
    fetch(&mut g, "https://www.nature.com/articles/s42256-025-01169-6");
    assert_eq!(
        g.check_finish("See arxiv.org/abs/2306.05685 and nature.com/articles/s42256-025-01169-6/"),
        Verdict::Allow
    );
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://arxiv.org/abs/2306.05685");
    fetch(&mut g, "https://www.nature.com/articles/s42256-025-01169-6");
    let Verdict::Refuse { guard, message } =
        g.check_finish("See https://arxiv.org/abs/2306.05685 and https://example.com/made-up")
    else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "citations");
    assert!(message.contains("cites 1 of"), "{message}");
    assert!(message.starts_with("Not finished: cite your sources."));
}

#[test]
fn one_seen_page_needs_one_citation() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://a.org/one");
    assert_eq!(
        g.check_finish("It says so: https://a.org/one"),
        Verdict::Allow
    );
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://a.org/one");
    let Verdict::Refuse { guard, message } = g.check_finish("It says so.") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "citations");
    assert!(message.contains("cites 0 of"), "{message}");
}

#[test]
fn failed_fetch_is_not_a_seen_url() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://a.org/one");
    g.observe(
        "c",
        "web_fetch",
        &json!({"url": "https://b.org/two"}),
        &ToolOutput::err("HTTP 404"),
    );
    // The failed page must not count as seen: citing only the fetched page is enough.
    assert_eq!(g.check_finish("https://a.org/one"), Verdict::Allow);
}

#[test]
fn citations_apply_when_a_non_research_run_used_the_web() {
    let mut g = Guards::new(&GuardConfig::default(), "tidy up", Path::new("/tmp/ws"));
    assert_eq!(g.check_finish("done"), Verdict::Allow);
    fetch(&mut g, "https://a.org/one");
    assert!(refused(&g.check_finish("done")));
}

#[test]
fn switches_turn_each_guard_off() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = GuardConfig {
        deliverable: false,
        research: false,
        citations: false,
        ..GuardConfig::default()
    };
    let mut g = Guards::new(&cfg, "what is X? write out.md", dir.path());
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn answer_urls_rules() {
    assert_eq!(
        answer_urls("see arxiv.org/abs/2306.05685, and https://x.org/a."),
        vec!["arxiv.org/abs/2306.05685", "x.org/a"]
    );
    assert!(answer_urls("arXiv:2406.12624 and ab_buggy.py and user@host.com/x").is_empty());
    assert_eq!(
        answer_urls("HTTPS://WWW.Example.COM/Path/)"),
        vec!["example.com/Path"]
    );
}

#[test]
fn answer_urls_see_through_markdown() {
    for text in [
        "[https://a.org/x](https://a.org/x)",
        "[a.org/x](https://a.org/x)",
        "**https://a.org/x**",
        "*a.org/x*",
        "_a.org/x_",
        "<https://a.org/x>",
    ] {
        assert_eq!(answer_urls(text), vec!["a.org/x"], "{text}");
    }
    assert_eq!(
        answer_urls("foo_a.org/x and snake_case.org/y"),
        Vec::<String>::new()
    );
}

#[test]
fn each_guard_refuses_independently() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = Guards::new(
        &GuardConfig::default(),
        "fix a.py and write notes.md",
        dir.path(),
    );
    write(&mut g, "a.py");
    // Verification refuses up to max_refusals (2) times, ahead of the deliverable.
    for _ in 0..2 {
        let Verdict::Refuse { guard, .. } = g.check_finish("x") else {
            panic!("expected refuse");
        };
        assert_eq!(guard, "verification");
    }
    tests_run(&mut g, true);
    let Verdict::Refuse { guard, .. } = g.check_finish("x") else {
        panic!("expected refuse");
    };
    assert_eq!(guard, "deliverable");
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn verification_block_still_comes_after_other_refusals_are_spent() {
    let dir = tempfile::tempdir().unwrap();
    let mut g = Guards::new(
        &GuardConfig::default(),
        "fix a.py and write notes.md",
        dir.path(),
    );
    write(&mut g, "a.py");
    assert!(refused(&g.check_finish("x")));
    assert!(refused(&g.check_finish("x")));
    assert!(matches!(g.check_finish("x"), Verdict::Block { .. }));
}

#[test]
fn bare_substring_does_not_verify() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    shell(&mut g, "python3 data.py", json!(0));
    assert!(refused(&g.check_finish("x")));
    let mut g = guards(GuardConfig::default());
    write(&mut g, "ab.py");
    shell(&mut g, "python3 cab.py", json!(0));
    assert!(refused(&g.check_finish("x")));
    for cmd in ["python3 a.py", "python3 ./a.py"] {
        let mut g = guards(GuardConfig::default());
        write(&mut g, "a.py");
        shell(&mut g, cmd, json!(0));
        assert_eq!(g.check_finish("x"), Verdict::Allow, "{cmd}");
    }
}

#[test]
fn sh_extension_is_not_an_interpreter() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "fix.sh");
    shell(&mut g, "cat fix.sh", json!(0));
    assert!(refused(&g.check_finish("x")));
    shell(&mut g, "bash fix.sh", json!(0));
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn failed_web_call_does_not_trigger_citations() {
    let mut g = Guards::new(&GuardConfig::default(), "tidy up", Path::new("/tmp/ws"));
    g.observe(
        "c",
        "web_fetch",
        &json!({"url": "https://a.org/one"}),
        &ToolOutput::err("HTTP 500"),
    );
    g.observe(
        "c",
        "web_search",
        &json!({"query": "q"}),
        &ToolOutput::err("down"),
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn bare_domains_do_not_count_as_citations() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://arxiv.org/abs/2306.05685");
    fetch(&mut g, "https://www.nature.com/articles/s1");
    assert!(refused(
        &g.check_finish("see https://arxiv.org/ and https://nature.com")
    ));
}

#[test]
fn prefix_match_only_at_segment_boundary() {
    let cite = |seen: &str, ans: &str| {
        let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
        fetch(&mut g, seen);
        fetch(&mut g, "https://other.org/page");
        g.check_finish(&format!("{ans} https://other.org/page")) == Verdict::Allow
    };
    assert!(!cite(
        "https://arxiv.org/abs/2306.05685",
        "arxiv.org/abs/2306.0568"
    ));
    assert!(cite(
        "https://arxiv.org/abs/2306.05685v2",
        "arxiv.org/abs/2306.05685"
    ));
    assert!(cite(
        "https://arxiv.org/abs/2306.05685",
        "arxiv.org/abs/2306.05685"
    ));
    assert!(cite("https://a.org/x", "a.org/x/sub"));
    assert!(cite("https://a.org/x?q=1", "a.org/x"));
    assert!(!cite("https://a.org/x", "a.org/xy"));
}

#[test]
fn pathless_seen_url_does_not_vouch_for_deep_links() {
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://arxiv.org");
    assert_eq!(
        g.check_finish("arxiv.org/abs/9999.99999 and other.org/page"),
        Verdict::Allow
    );
    let mut g = Guards::new(&GuardConfig::default(), "what is X?", Path::new("/tmp/ws"));
    fetch(&mut g, "https://arxiv.org");
    fetch(&mut g, "https://a.org/x");
    fetch(&mut g, "https://b.org/y");
    let Verdict::Refuse { message, .. } = g.check_finish("arxiv.org/abs/9999.99999 and a.org/x")
    else {
        panic!("expected refuse");
    };
    assert!(message.contains("cites 1 of"), "{message}");
}

#[test]
fn search_results_without_urls_do_not_trigger_citations() {
    let mut g = Guards::new(&GuardConfig::default(), "tidy up", Path::new("/tmp/ws"));
    search(&mut g, "1. A title with no link\n   snippet");
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

fn loop_cfg() -> GuardConfig {
    GuardConfig {
        loop_repeat: 3,
        ..GuardConfig::default()
    }
}

fn read_same(g: &mut Guards) -> Option<lm_core::guards::LoopSignal> {
    g.observe(
        "c",
        "read_file",
        &json!({"path": "a.txt"}),
        &ToolOutput::ok("same"),
    )
}

#[test]
fn third_identical_call_nudges_fourth_stops() {
    use lm_core::guards::LoopSignal;
    let mut g = guards(loop_cfg());
    assert_eq!(read_same(&mut g), None);
    assert_eq!(read_same(&mut g), None);
    assert_eq!(
        read_same(&mut g),
        Some(LoopSignal::Nudge(
            "You have called read_file with the same arguments 3 times and got the same result each time. Try a different approach, or finish with what you have.".into()
        ))
    );
    assert_eq!(
        read_same(&mut g),
        Some(LoopSignal::Stop(
            "loop: read_file repeated 4 times with the same result".into()
        ))
    );
}

#[test]
fn same_call_with_changing_result_is_not_a_loop() {
    let mut g = guards(loop_cfg());
    for i in 0..5 {
        let out = ToolOutput::ok(format!("Fri Dec {i}"));
        assert_eq!(
            g.observe("c", "shell", &json!({"command": "date"}), &out),
            None
        );
    }
}

#[test]
fn argument_key_order_does_not_change_the_signature() {
    let mut g = guards(loop_cfg());
    let out = ToolOutput::ok("x");
    let a: Value = serde_json::from_str(r#"{"a":1,"b":2}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap();
    g.observe("c", "t", &a, &out);
    g.observe("c", "t", &b, &out);
    assert!(g.observe("c", "t", &a, &out).is_some());
}

#[test]
fn loop_detection_off_gives_no_signal() {
    let mut cfg = loop_cfg();
    cfg.loop_detection = false;
    let mut g = guards(cfg);
    for _ in 0..6 {
        assert_eq!(read_same(&mut g), None);
    }
    let mut cfg = loop_cfg();
    cfg.enabled = false;
    let mut g = guards(cfg);
    for _ in 0..6 {
        assert_eq!(read_same(&mut g), None);
    }
}

#[test]
fn run_tests_after_each_new_edit_is_not_a_loop() {
    let mut g = guards(loop_cfg());
    for i in 0..4 {
        let w = ToolOutput::ok("wrote");
        g.observe(
            "c",
            "edit_file",
            &json!({"path": "a.py", "old": format!("v{i}"), "new": format!("v{}", i + 1)}),
            &w,
        );
        let out = ToolOutput::ok("1 failed").with_meta(json!({"passed": false, "exit_code": 1}));
        assert_eq!(
            g.observe("c", "run_tests", &json!({}), &out),
            None,
            "run {i}"
        );
    }
}

#[test]
fn identical_repeated_writes_are_still_a_loop() {
    use lm_core::guards::LoopSignal;
    let mut g = guards(loop_cfg());
    let args = json!({"path": "a.py", "content": "x"});
    let out = ToolOutput::ok("wrote");
    assert_eq!(g.observe("c", "write_file", &args, &out), None);
    assert_eq!(g.observe("c", "write_file", &args, &out), None);
    assert!(matches!(
        g.observe("c", "write_file", &args, &out),
        Some(LoopSignal::Nudge(_))
    ));
    assert!(matches!(
        g.observe("c", "write_file", &args, &out),
        Some(LoopSignal::Stop(_))
    ));
}

fn read_as(g: &mut Guards, id: &str) -> Option<lm_core::guards::LoopSignal> {
    g.observe(
        id,
        "read_file",
        &json!({"path": "a.txt"}),
        &ToolOutput::ok("same"),
    )
}

#[test]
fn a_forgotten_call_no_longer_counts_toward_a_loop() {
    use lm_core::guards::LoopSignal;
    let mut g = guards(loop_cfg());
    assert_eq!(read_as(&mut g, "r1"), None);
    assert_eq!(read_as(&mut g, "r2"), None);
    // Compaction took r1's result out of view, so reading the file again is not a repeat.
    g.forget_call("r1");
    assert_eq!(read_as(&mut g, "r3"), None);
    // r2 and r3 are still in view: a third visible copy nudges.
    assert!(matches!(read_as(&mut g, "r4"), Some(LoopSignal::Nudge(_))));
}

#[test]
fn forgetting_a_call_twice_or_an_unknown_call_changes_nothing() {
    use lm_core::guards::LoopSignal;
    let mut g = guards(loop_cfg());
    g.forget_call("nope");
    assert_eq!(read_as(&mut g, "r1"), None);
    assert_eq!(read_as(&mut g, "r2"), None);
    g.forget_call("r1");
    g.forget_call("r1");
    g.forget_call("nope");
    // Only r1 left the count: r2 and r3 make 2, and r4 makes 3.
    assert_eq!(read_as(&mut g, "r3"), None);
    assert!(matches!(read_as(&mut g, "r4"), Some(LoopSignal::Nudge(_))));
}

const VERIFYING: &[(&str, &str, &str)] = &[
    (
        "ab_buggy.py",
        "cd /ws && python3 - <<'EOF'\nfrom ab_buggy import average\nprint(average([1,2,3]))\nEOF",
        "heredoc body names the edited stem",
    ),
    ("a.py", "cd /ws && python -m pytest x.py", "pytest after cd"),
    ("a.py", "python3 a.py", "plain interpreter run"),
    ("a.py", "pytest -q && echo ok", "&& after the runner"),
    ("a.py", "FOO=1 python3 a.py", "leading assignment"),
    ("fix.sh", "bash fix.sh", "bash on a path"),
    ("a.py", "python -m pytest t.py 2>&1", "redirection is fine"),
    (
        "a.py",
        "python -m pytest t.py > out.txt 2>&1 && cat out.txt",
        "redirects",
    ),
    ("a.py", "pytest -q &>/dev/null", "&> is a redirection"),
    ("a.py", "pytest -q\n", "trailing newline"),
    ("a.py", "pytest -q\n\n   \n", "trailing blank lines"),
    ("a.py", "cd /ws && \\\n  pytest -q", "line continuation"),
    (
        "a.py",
        "cd /ws; pytest -q",
        "runner is the last statement after ;",
    ),
    (
        "a.py",
        "cd /ws\npytest -q",
        "runner is the last statement after newline",
    ),
    (
        "a.py",
        "cd /ws\npython3 a.py\n",
        "interpreter last statement",
    ),
    (
        "a.py",
        "cd /ws && python3 - <<'EOF'\nimport a\nEOF\n",
        "newline after the heredoc terminator",
    ),
    ("a.py", "cd /ws &&\npytest -q", "newline after &&"),
    (
        "a.py",
        "cd /ws &&\n  pytest -q\n",
        "newline after && with indent",
    ),
    (
        "a.py",
        "pytest -q &&\necho ok",
        "same as pytest -q && echo ok",
    ),
    ("a.py", "pytest -q  # run them", "trailing comment"),
    (
        "a.py",
        "# Let's run the tests\npytest -q",
        "apostrophe in a comment",
    ),
    (
        "a.py",
        "echo \"it's\" && \\\n  pytest -q",
        "apostrophe in double quotes",
    ),
    ("a.py", "cd /ws && \\\r\n  pytest -q", "CRLF continuation"),
];

const NOT_VERIFYING: &[(&str, &str)] = &[
    ("a.py", "python -m pytest t.py -v 2>&1 | tail -40"),
    ("a.py", "pytest -q; echo done"),
    ("a.py", "pytest || true"),
    ("a.py", "pytest &"),
    ("a.py", "pip install pytest"),
    ("a.py", "python3 -c 'import pytest'"),
    ("a.py", "grep -n unittest t.py"),
    ("fix.sh", "grep -n sh fix.sh"),
    ("a.py", "cat a.py"),
    ("a.py", "echo pytest"),
    ("a.py", "echo 'x && pytest'"),
    ("a.py", "python3 a.py | tee log"),
    ("a.py", "python3 a.py\necho done"),
    ("a.py", "pytest -q & wait"),
    ("a.py", "pytest && echo a | cat"),
    ("a.py", "python3 - <<'EOF'\nimport a\nEOF\necho done"),
    ("a.py", "cat <<'EOF'\npytest a.py\nEOF"),
    ("a.py", "pytest -q\necho done"),
    ("a.py", "pytest -q &\n"),
    ("a.py", "pytest -q | tail -5\n"),
    ("a.py", "echo 'pytest; x'"),
    (
        "a.py",
        "cd /ws && python3 - <<'EOF'\nimport a\nEOF\necho done",
    ),
    ("a.py", "which pytest ||\npytest -q"),
    ("a.py", "pytest -q |\ntail -3"),
    (
        "a.py",
        "python3 a.py  # it's the main script\necho \"exit code: $?\"",
    ),
    ("a.py", "pytest -q\r\necho done"),
];

#[test]
fn verification_rule_through_the_guards() {
    for (file, cmd, why) in VERIFYING {
        let mut g = guards(GuardConfig::default());
        write(&mut g, file);
        shell(&mut g, cmd, json!(0));
        assert_eq!(g.check_finish("x"), Verdict::Allow, "{why}: {cmd}");
    }
    for (file, cmd) in NOT_VERIFYING {
        let mut g = guards(GuardConfig::default());
        write(&mut g, file);
        shell(&mut g, cmd, json!(0));
        assert!(refused(&g.check_finish("x")), "{cmd}");
    }
}

#[test]
fn passing_run_tests_still_verifies() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    tests_run(&mut g, true);
    assert_eq!(g.check_finish("x"), Verdict::Allow);
}

#[test]
fn command_verifies_rule_directly() {
    for (file, cmd, why) in VERIFYING {
        assert!(command_verifies(cmd, &[file.to_string()]), "{why}: {cmd}");
    }
    for (file, cmd) in NOT_VERIFYING {
        assert!(!command_verifies(cmd, &[file.to_string()]), "{cmd}");
    }
    // The stem appears only inside the heredoc body, yet the name match sees it.
    let edited = ["ab_buggy.py".to_string()];
    assert!(command_verifies(
        "cd /ws && python3 - <<'EOF'\nfrom ab_buggy import average\nEOF",
        &edited
    ));
    // A pipe inside a heredoc body is not command structure.
    assert!(command_verifies(
        "python3 - <<EOF\nfrom ab_buggy import x | y; z &\nEOF",
        &edited
    ));
    // No edited file named: an interpreter run proves nothing, a test runner still does.
    assert!(!command_verifies("python3 other.py", &edited));
    assert!(command_verifies("cargo test", &edited));
}

fn shell_out(g: &mut Guards, command: &str, output: &str) {
    let out = ToolOutput::ok(output).with_meta(json!({"exit_code": 0, "timed_out": false}));
    g.observe("c", "shell", &json!({"command": command}), &out);
}

#[test]
fn no_op_write_does_not_reset_verification() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    tests_run(&mut g, true);
    let noop = ToolOutput::ok("unchanged: a.py already has this content")
        .with_meta(json!({"changed": false}));
    g.observe(
        "c",
        "write_file",
        &json!({"path": "a.py", "content": "x"}),
        &noop,
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn no_op_write_is_not_an_edit() {
    let mut g = guards(GuardConfig::default());
    let noop = ToolOutput::ok("unchanged").with_meta(json!({"changed": false}));
    g.observe(
        "c",
        "write_file",
        &json!({"path": "a.py", "content": "x"}),
        &noop,
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn exit_0_with_test_failed_text_does_not_verify() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(
        &mut g,
        "python3 test_calc.py calc.py",
        "Test failed: 3 != 4\n",
    );
    assert!(refused(&g.check_finish("done")));
}

#[test]
fn exit_0_with_zero_failed_still_verifies() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    shell_out(
        &mut g,
        "pytest",
        "===== 5 passed, 0 failed in 0.1s =====\n0 tests failed\n",
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn nonzero_count_next_to_zero_count_blocks() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    shell_out(&mut g, "pytest", "0 failed\n2 failed, 3 passed\n");
    assert!(refused(&g.check_finish("done")));
}

#[test]
fn assertion_error_text_alone_does_not_block() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "a.py");
    shell_out(
        &mut g,
        "python3 a.py",
        "caught AssertionError as expected\nok\n",
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn refusal_quotes_the_marker_line() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(
        &mut g,
        "python3 calc.py",
        "start\n  Test failed: 3 != 4  \nend\n",
    );
    let Verdict::Refuse { guard, message } = g.check_finish("done") else {
        panic!("expected a refusal");
    };
    assert_eq!(guard, "verification");
    assert_eq!(
        message,
        "Your last check of calc.py exited 0 but printed: \"Test failed: 3 != 4\". A check must exit non-zero when it fails. Fix the code, or make the check fail loudly, then run it again."
    );
}

#[test]
fn refusal_text_reverts_when_a_later_run_is_not_a_marker_hit() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(&mut g, "python3 calc.py", "Test failed\n");
    let out = ToolOutput::ok("boom").with_meta(json!({"exit_code": 1, "timed_out": false}));
    g.observe("c", "shell", &json!({"command": "python3 calc.py"}), &out);
    let Verdict::Refuse { message, .. } = g.check_finish("done") else {
        panic!("expected a refusal");
    };
    assert!(
        message.starts_with("Not finished: you edited calc.py"),
        "{message}"
    );
}

#[test]
fn marker_hit_is_logged() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    assert!(g.drain_events().is_empty());
    let long = format!("Test failed {}", "x".repeat(300));
    shell_out(&mut g, "python3 calc.py", &format!("a\n{long}\n"));
    let ev = g.drain_events();
    assert_eq!(ev.len(), 1);
    assert_eq!((ev[0].0, ev[0].1), ("verification", "marker"));
    assert!(ev[0].2.starts_with("Test failed"));
    assert_eq!(ev[0].2.chars().count(), 200);
    assert!(g.drain_events().is_empty());
}

#[test]
fn new_edit_clears_the_marker_hit_refusal_text() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(&mut g, "python3 calc.py", "Test failed\n");
    write(&mut g, "calc.py");
    let Verdict::Refuse { message, .. } = g.check_finish("done") else {
        panic!("expected a refusal");
    };
    assert!(message.starts_with("Not finished: you edited"), "{message}");
}

#[test]
fn passing_run_after_marker_hit_verifies() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(&mut g, "python3 calc.py", "Test failed\n");
    shell_out(&mut g, "python3 calc.py", "all good\n");
    assert_eq!(g.check_finish("done"), Verdict::Allow);
}

#[test]
fn empty_marker_list_restores_the_s2_rule() {
    let cfg = GuardConfig {
        failure_markers: vec![],
        ..GuardConfig::default()
    };
    let mut g = guards(cfg);
    write(&mut g, "calc.py");
    shell_out(
        &mut g,
        "python3 calc.py",
        "Test failed\nTraceback (most recent call last)\n",
    );
    assert_eq!(g.check_finish("done"), Verdict::Allow);
    assert!(g.drain_events().is_empty());
}

#[test]
fn failing_run_tests_clears_the_marker_hit_refusal_text() {
    let mut g = guards(GuardConfig::default());
    write(&mut g, "calc.py");
    shell_out(&mut g, "python3 calc.py", "Test failed\n");
    tests_run(&mut g, false);
    let Verdict::Refuse { message, .. } = g.check_finish("done") else {
        panic!("expected a refusal");
    };
    assert!(
        message.starts_with("Not finished: you edited calc.py"),
        "{message}"
    );
}

mod read_before_edit {
    use super::*;

    fn read_file(g: &mut Guards, path: &str) {
        let out = ToolOutput::ok("contents");
        g.observe("c", "read_file", &json!({"path": path}), &out);
    }

    /// Stands in for the tool: runs `write_file` against the disk, then reports it to the guards.
    fn write_through(g: &mut Guards, dir: &Path, path: &str, content: &str) -> Option<String> {
        let args = json!({"path": path, "content": content});
        if let Some((_, msg)) = g.before_call("write_file", &args) {
            return Some(msg);
        }
        std::fs::write(dir.join(path), content).unwrap();
        g.observe("c", "write_file", &args, &ToolOutput::ok("wrote"));
        None
    }

    fn edit_through(g: &mut Guards, dir: &Path, path: &str, new: &str) -> Option<String> {
        let args = json!({"path": path, "old_string": "old", "new_string": new});
        if let Some((_, msg)) = g.before_call("edit_file", &args) {
            return Some(msg);
        }
        std::fs::write(dir.join(path), new).unwrap();
        g.observe("c", "edit_file", &args, &ToolOutput::ok("edited"));
        None
    }

    fn setup(cfg: GuardConfig) -> (tempfile::TempDir, Guards) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.py"), "old").unwrap();
        let g = Guards::new(&cfg, "goal", dir.path());
        (dir, g)
    }

    #[tokio::test]
    async fn read_symbol_counts_as_a_read_for_edits() {
        let (dir, mut g) = setup(GuardConfig::default());
        std::fs::write(dir.path().join("a.py"), "def old():\n    pass\n").unwrap();
        let ctx = lm_tools::ToolCtx {
            workspace: dir.path().to_path_buf(),
            cancel: tokio_util::sync::CancellationToken::new(),
            max_output_chars: 10_000,
            shell_timeout: std::time::Duration::from_secs(5),
            searxng_url: String::new(),
            search_interval: std::time::Duration::ZERO,
            search_retry_wait: std::time::Duration::ZERO,
        };
        let reg = lm_tools::Registry::standard(&["read_symbol".to_string()]);
        let args = json!({"name": "old"});
        let out = reg
            .get("read_symbol")
            .unwrap()
            .call(args.clone(), &ctx)
            .await;
        assert!(!out.is_error, "{}", out.content);
        g.observe("c", "read_symbol", &args, &out);
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
    }

    #[test]
    fn edit_without_read_is_denied_and_not_run() {
        let (dir, mut g) = setup(GuardConfig::default());
        let denied = edit_through(&mut g, dir.path(), "a.py", "new");
        assert_eq!(denied.as_deref(), Some("Read a.py before editing it."));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "old"
        );
        let (name, _) = g
            .before_call("write_file", &json!({"path": "a.py", "content": "x"}))
            .unwrap();
        assert_eq!(name, "read_before_edit");
    }

    #[test]
    fn read_then_edit_is_allowed() {
        let (dir, mut g) = setup(GuardConfig::default());
        read_file(&mut g, "a.py");
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "new"
        );
    }

    #[test]
    fn own_write_counts_as_read() {
        let (dir, mut g) = setup(GuardConfig::default());
        assert_eq!(write_through(&mut g, dir.path(), "b.py", "old"), None);
        assert_eq!(edit_through(&mut g, dir.path(), "b.py", "new"), None);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.py")).unwrap(),
            "new"
        );
    }

    #[test]
    fn external_change_requires_a_new_read() {
        let (dir, mut g) = setup(GuardConfig::default());
        read_file(&mut g, "a.py");
        std::fs::write(dir.path().join("a.py"), "changed by shell").unwrap();
        let denied = edit_through(&mut g, dir.path(), "a.py", "new");
        assert_eq!(
            denied.as_deref(),
            Some("a.py changed since you last read it; read it again before editing.")
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "changed by shell"
        );
        read_file(&mut g, "a.py");
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
    }

    #[test]
    fn writing_a_new_file_needs_no_read() {
        let (dir, mut g) = setup(GuardConfig::default());
        assert_eq!(write_through(&mut g, dir.path(), "new.py", "x"), None);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("new.py")).unwrap(),
            "x"
        );
    }

    #[test]
    fn forgotten_read_requires_a_new_read() {
        let (dir, mut g) = setup(GuardConfig::default());
        read_file(&mut g, "a.py");
        g.forget_read("./a.py");
        let denied = edit_through(&mut g, dir.path(), "a.py", "new");
        assert_eq!(
            denied.as_deref(),
            Some(
                "a.py: your earlier read was dropped to save context; read it again before editing."
            )
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "old"
        );
        // Forgetting a file never read changes nothing about the first refusal's text.
        g.forget_read("b.py");
        std::fs::write(dir.path().join("b.py"), "old").unwrap();
        let unread = edit_through(&mut g, dir.path(), "b.py", "new");
        assert_eq!(unread.as_deref(), Some("Read b.py before editing it."));
    }

    #[test]
    fn note_read_lets_a_forgotten_file_be_edited() {
        let (dir, mut g) = setup(GuardConfig::default());
        read_file(&mut g, "a.py");
        g.forget_read("a.py");
        assert!(edit_through(&mut g, dir.path(), "a.py", "mid").is_some());
        g.note_read("a.py");
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "new"
        );
    }

    #[test]
    fn read_before_edit_off_allows_an_unread_edit() {
        let cfg = GuardConfig {
            read_before_edit: false,
            ..GuardConfig::default()
        };
        let (dir, mut g) = setup(cfg);
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.py")).unwrap(),
            "new"
        );
    }

    #[test]
    fn read_symbol_counts_as_a_read_via_its_meta_path() {
        let (dir, mut g) = setup(GuardConfig::default());
        let out = ToolOutput::ok("fn").with_meta(json!({"path": "a.py"}));
        g.observe("c", "read_symbol", &json!({"name": "f"}), &out);
        assert_eq!(edit_through(&mut g, dir.path(), "a.py", "new"), None);
    }

    #[test]
    fn failed_read_does_not_count_and_missing_target_is_left_to_the_tool() {
        let (dir, mut g) = setup(GuardConfig::default());
        g.observe(
            "c",
            "read_file",
            &json!({"path": "a.py"}),
            &ToolOutput::err("boom"),
        );
        assert!(edit_through(&mut g, dir.path(), "a.py", "new").is_some());
        let missing = json!({"path": "nope.py", "old_string": "a", "new_string": "b"});
        assert_eq!(g.before_call("edit_file", &missing), None);
        assert_eq!(g.before_call("edit_file", &json!({})), None);
        let outside = json!({"path": "/etc/hosts", "content": "x"});
        assert_eq!(g.before_call("write_file", &outside), None);
    }
}

mod scope {
    use super::*;

    const GOAL: &str = "Fix the bug in ab_buggy.py so that it passes its checks.";

    fn setup(goal: &str, cfg: GuardConfig) -> (tempfile::TempDir, Guards) {
        let dir = tempfile::tempdir().unwrap();
        for f in ["ab_buggy.py", "ab_factorial.py", "ab_sum.py"] {
            std::fs::write(dir.path().join(f), "# bug: off by one\n").unwrap();
        }
        let g = Guards::new(&cfg, goal, dir.path());
        (dir, g)
    }

    fn edit(g: &mut Guards, path: &str) -> Option<(&'static str, String)> {
        g.before_call(
            "edit_file",
            &json!({"path": path, "old_string": "a", "new_string": "b"}),
        )
    }

    fn no_read_check() -> GuardConfig {
        GuardConfig {
            read_before_edit: false,
            ..GuardConfig::default()
        }
    }

    #[test]
    fn g1_sibling_edit_is_refused_once() {
        let (_dir, mut g) = setup(GOAL, GuardConfig::default());
        let (name, msg) = edit(&mut g, "ab_factorial.py").unwrap();
        assert_eq!(name, "scope");
        assert_eq!(
            msg,
            "The goal names ab_buggy.py; ab_factorial.py is not one of them. If the goal needs \
             this change, repeat the same call. Otherwise leave ab_factorial.py alone and \
             mention the problem in your answer."
        );
        // The sibling is refused once per path: another sibling is refused too.
        assert_eq!(edit(&mut g, "ab_sum.py").unwrap().0, "scope");
    }

    #[test]
    fn named_file_is_not_refused() {
        let (_dir, mut g) = setup(GOAL, no_read_check());
        assert_eq!(edit(&mut g, "ab_buggy.py"), None);
        assert_eq!(edit(&mut g, "./ab_buggy.py"), None);
    }

    #[test]
    fn repeating_the_edit_goes_through() {
        let (_dir, mut g) = setup(GOAL, no_read_check());
        assert!(edit(&mut g, "ab_factorial.py").is_some());
        assert_eq!(edit(&mut g, "ab_factorial.py"), None);
    }

    #[test]
    fn scope_check_runs_before_read_before_edit() {
        let (_dir, mut g) = setup(GOAL, GuardConfig::default());
        assert_eq!(edit(&mut g, "ab_factorial.py").unwrap().0, "scope");
        assert_eq!(
            edit(&mut g, "ab_factorial.py").unwrap().0,
            "read_before_edit"
        );
    }

    #[test]
    fn new_files_are_exempt() {
        let (_dir, mut g) = setup(GOAL, no_read_check());
        let args = json!({"path": "notes.md", "content": "x"});
        assert_eq!(g.before_call("write_file", &args), None);
    }

    #[test]
    fn files_the_run_created_are_exempt() {
        let (dir, mut g) = setup(GOAL, no_read_check());
        let args = json!({"path": "helper.py", "content": "x"});
        assert_eq!(g.before_call("write_file", &args), None);
        std::fs::write(dir.path().join("helper.py"), "x").unwrap();
        assert_eq!(edit(&mut g, "helper.py"), None);
    }

    #[test]
    fn goal_naming_no_file_turns_the_check_off() {
        let (_dir, mut g) = setup("Fix the bug in the buggy module.", no_read_check());
        assert_eq!(edit(&mut g, "ab_factorial.py"), None);
    }

    #[test]
    fn scope_off_allows_everything() {
        let cfg = GuardConfig {
            scope: false,
            ..no_read_check()
        };
        let (_dir, mut g) = setup(GOAL, cfg);
        assert_eq!(edit(&mut g, "ab_factorial.py"), None);
    }

    #[test]
    fn unresolvable_calls_are_left_to_the_tool() {
        let (_dir, mut g) = setup(GOAL, no_read_check());
        assert_eq!(edit(&mut g, "../outside.py"), None);
        assert_eq!(edit(&mut g, "missing.py"), None);
        assert_eq!(g.before_call("edit_file", &json!({})), None);
        // A missing file is not counted as refused: a later same-named file still is.
        assert_eq!(
            g.before_call("read_file", &json!({"path": "ab_sum.py"})),
            None
        );
    }

    #[test]
    fn mentions_name_files_that_do_not_exist_yet_and_list_every_one() {
        let (_dir, mut g) = setup(
            "Fix ab_buggy.py, then write report.md.",
            GuardConfig::default(),
        );
        let (_, msg) = edit(&mut g, "ab_sum.py").unwrap();
        assert!(
            msg.starts_with("The goal names ab_buggy.py, report.md; ab_sum.py is not"),
            "{msg}"
        );
    }

    #[test]
    fn directory_mentions_do_not_widen_the_set() {
        let (dir, mut g) = setup("Work in {ws}/engine on fix.rs please", no_read_check());
        std::fs::create_dir(dir.path().join("engine")).unwrap();
        std::fs::write(dir.path().join("engine/other.rs"), "x").unwrap();
        assert_eq!(edit(&mut g, "engine/other.rs").unwrap().0, "scope");
    }

    #[test]
    fn e1_prompt_names_copy_rs() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../bench/labbench/goals.toml"
        );
        let doc: toml::Value = std::fs::read_to_string(path).unwrap().parse().unwrap();
        let prompt = doc["goals"]["e1"]["prompt"].as_str().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().to_str().unwrap();
        let goal = prompt.replace("{ws}", ws);
        let src = dir.path().join("engine/crates/core/src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("copy.rs"), "x").unwrap();
        std::fs::write(src.join("state.rs"), "x").unwrap();
        let mut g = Guards::new(&no_read_check(), &goal, dir.path());
        assert_eq!(edit(&mut g, "engine/crates/core/src/copy.rs"), None);
        assert_eq!(
            edit(&mut g, "engine/crates/core/src/state.rs").unwrap().0,
            "scope"
        );
        assert_eq!(edit(&mut g, "engine/crates/core/src/state.rs"), None);
    }
}
