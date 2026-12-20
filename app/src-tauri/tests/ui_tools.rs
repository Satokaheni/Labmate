//! Tool calls and results as rows show them: labels, details, edit counts, facts, and the caps.

use std::path::Path;

use labmate_app::ui_event::{CallView, UiEvent, from_stored};
use lm_store::EventKind;
use serde_json::{Value, json};

const WS: &str = "/Users/you/ab-fixtures";

fn stored(kind: EventKind, payload: Value) -> UiEvent {
    from_stored(kind, &payload, Path::new(WS))
}

fn call(id: &str, name: &str, arguments: &str) -> Value {
    json!({ "id": id, "name": name, "arguments": arguments })
}

fn only_call(event: UiEvent) -> CallView {
    match event {
        UiEvent::ToolStarted { call, .. } => call,
        other => panic!("expected tool_started, got {other:?}"),
    }
}

#[test]
fn a_tool_call_maps_its_label_and_a_workspace_relative_path() {
    let inside = stored(
        EventKind::ToolCall,
        call(
            "a",
            "read_file",
            "{\"path\":\"/Users/you/ab-fixtures/ab_buggy.py\"}",
        ),
    );
    let c = only_call(inside);
    assert_eq!(
        (c.label.as_str(), c.detail.as_str()),
        ("Read", "ab_buggy.py")
    );
    assert_eq!(c.name, "read_file");
    assert_eq!(c.id, "a");

    // A relative path inside the workspace is already relative.
    let relative = only_call(stored(
        EventKind::ToolCall,
        call(
            "b",
            "write_file",
            "{\"path\":\"test_ab_buggy.py\",\"content\":\"x\"}",
        ),
    ));
    assert_eq!(
        (relative.label.as_str(), relative.detail.as_str()),
        ("Wrote", "test_ab_buggy.py")
    );

    // A path outside the workspace is shown as written.
    let outside = only_call(stored(
        EventKind::ToolCall,
        call("c", "read_file", "{\"path\":\"/etc/hosts\"}"),
    ));
    assert_eq!(outside.detail, "/etc/hosts");
}

#[test]
fn every_tool_name_has_its_label_and_detail() {
    let cases = [
        ("read_symbol", "{\"name\":\"average\"}", "Read", "average"),
        (
            "read_symbol",
            "{\"name\":\"average\",\"path\":\"/Users/you/ab-fixtures/ab_buggy.py\"}",
            "Read",
            "ab_buggy.py",
        ),
        (
            "edit_file",
            "{\"path\":\"ab_buggy.py\",\"old_string\":\"a\",\"new_string\":\"b\"}",
            "Edited",
            "ab_buggy.py",
        ),
        ("list_dir", "{\"path\":\".\"}", "Listed", "."),
        ("glob", "{\"pattern\":\"*.py\"}", "Searched", "*.py"),
        ("grep", "{\"pattern\":\"range\"}", "Searched", "range"),
        (
            "find_symbol",
            "{\"name\":\"Game::seat_copy\"}",
            "Searched",
            "Game::seat_copy",
        ),
        (
            "run_tests",
            "{\"runner\":\"pytest\",\"path\":\"test_ab_buggy.py\"}",
            "Ran tests",
            "test_ab_buggy.py",
        ),
        (
            "web_search",
            "{\"query\":\"python range\"}",
            "Searched the web",
            "python range",
        ),
        (
            "web_fetch",
            "{\"url\":\"https://example.com/docs\"}",
            "Fetched",
            "https://example.com/docs",
        ),
        ("finish", "{\"answer\":\"Done.\"}", "Finish", ""),
        ("mystery_tool", "{\"x\":1}", "mystery_tool", ""),
    ];
    for (name, args, label, detail) in cases {
        let c = only_call(stored(EventKind::ToolCall, call("id", name, args)));
        assert_eq!(c.label, label, "label for {name}");
        assert_eq!(c.detail, detail, "detail for {name}");
    }
}

#[test]
fn a_shell_call_shows_its_first_line_and_keeps_the_whole_command() {
    let command = format!("cargo test -p calc\n{}", "echo ".repeat(100));
    let args = json!({ "command": command }).to_string();
    let c = only_call(stored(EventKind::ToolCall, call("s", "shell", &args)));
    assert_eq!(c.label, "Ran");
    assert_eq!(c.detail, "cargo test -p calc …");
    assert!(
        c.arguments.contains("echo echo"),
        "arguments keep the whole command"
    );
}

fn shell_detail(command: &str) -> String {
    let args = json!({ "command": command }).to_string();
    only_call(stored(EventKind::ToolCall, call("s", "shell", &args))).detail
}

#[test]
fn a_one_line_shell_command_shows_no_ellipsis() {
    assert_eq!(shell_detail("cargo test -p calc"), "cargo test -p calc");
}

#[test]
fn a_shell_command_with_a_trailing_line_break_shows_no_ellipsis() {
    assert_eq!(shell_detail("cargo test\n"), "cargo test");
    assert_eq!(shell_detail("cargo test\n\n  \n"), "cargo test");
}

#[test]
fn a_multi_line_shell_command_shows_the_ellipsis_after_its_first_line() {
    // The screen showed only `python3 -c "` for a script that went on for many lines.
    assert_eq!(
        shell_detail("python3 -c \"\nimport sys\nprint(1)\n\""),
        "python3 -c \" …"
    );
}

#[test]
fn a_long_first_line_with_more_lines_stays_within_200_characters_with_the_ellipsis() {
    let command = format!("{}\nprint(1)", "x".repeat(500));
    let detail = shell_detail(&command);
    assert_eq!(detail.chars().count(), 200);
    assert!(detail.ends_with(" …"), "{detail}");
}

#[test]
fn a_long_shell_first_line_is_cut_at_200_characters() {
    let args = json!({ "command": "x".repeat(500) }).to_string();
    let c = only_call(stored(EventKind::ToolCall, call("s", "shell", &args)));
    assert_eq!(c.detail.chars().count(), 200);
}

#[test]
fn edit_counts_are_the_changed_lines() {
    let args = json!({
        "path": "ab_buggy.py",
        "old_string": "def f(n):\n    return n + 1\n",
        "new_string": "def f(n):\n    return n\n",
    })
    .to_string();
    let c = only_call(stored(EventKind::ToolCall, call("e", "edit_file", &args)));
    assert_eq!((c.added, c.removed), (Some(1), Some(1)));

    let grow = json!({
        "path": "a.py", "old_string": "x = 1\n", "new_string": "x = 1\ny = 2\nz = 3\n",
    })
    .to_string();
    let g = only_call(stored(EventKind::ToolCall, call("g", "edit_file", &grow)));
    assert_eq!((g.added, g.removed), (Some(2), Some(0)));

    let other = only_call(stored(
        EventKind::ToolCall,
        call("w", "write_file", "{\"path\":\"a\"}"),
    ));
    assert_eq!((other.added, other.removed), (None, None));
}

#[test]
fn arguments_are_cut_to_4000_characters_on_a_character_boundary() {
    let content = "é".repeat(5000);
    let args = json!({ "path": "a.txt", "content": content }).to_string();
    let c = only_call(stored(EventKind::ToolCall, call("w", "write_file", &args)));
    assert_eq!(c.arguments.chars().count(), 4000);
    assert!(args.starts_with(&c.arguments));
}

#[test]
fn a_tool_result_maps_facts_from_run_tests() {
    let payload = json!({
        "id": "jxIT", "name": "run_tests", "is_error": false, "duration_ms": 505,
        "content": "FAILED: 4 of 6 tests (pytest)",
        "meta": {"compile_errors": 0, "errors": 0, "exit_code": 1, "failed": 4,
                 "passed": false, "runner": "pytest", "timed_out": false, "total": 6}
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone {
            id,
            ok,
            duration_ms,
            facts,
            preview,
            chars,
            cut,
            ..
        } => {
            assert_eq!(id, "jxIT");
            // A failing run is a tool that ran: the flag is the call's error state only.
            assert!(ok);
            assert_eq!(duration_ms, 505);
            assert_eq!(preview, "FAILED: 4 of 6 tests (pytest)");
            assert_eq!(chars, 29);
            assert!(!cut);
            let facts = facts.expect("run_tests gave metadata");
            assert_eq!(facts.exit_code, Some(1));
            assert_eq!(facts.tests_total, Some(6));
            assert_eq!(facts.tests_failed, Some(4));
            assert!(!facts.timed_out);
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_shell_result_reports_exit_code_and_timeout() {
    let payload = json!({
        "id": "s", "name": "shell", "is_error": true, "duration_ms": 9,
        "content": "exit_code: 2", "meta": {"exit_code": 2, "timed_out": true}
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone { ok, facts, .. } => {
            assert!(!ok);
            let facts = facts.expect("shell gave metadata");
            assert_eq!(facts.exit_code, Some(2));
            assert!(facts.timed_out);
            assert_eq!(facts.tests_total, None);
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_web_search_result_reports_its_count() {
    let payload = json!({
        "id": "w", "name": "web_search", "is_error": false, "duration_ms": 1200,
        "content": "3 results", "meta": {"backend_failure": false, "results": 3, "unresponsive": [], "attempts": 1}
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone { facts, .. } => assert_eq!(facts.unwrap().results, Some(3)),
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_cut_result_reports_its_full_length() {
    let content = "a".repeat(4000);
    let payload = json!({
        "id": "r", "name": "shell", "is_error": false, "duration_ms": 1,
        "content": content, "meta": null,
        "full_content": "a".repeat(9000), "full_chars": 9000
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone {
            preview,
            chars,
            cut,
            ..
        } => {
            assert_eq!(preview.chars().count(), 4000);
            assert_eq!(chars, 9000);
            assert!(cut);
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_malformed_tool_call_gets_empty_fields() {
    let c = only_call(stored(
        EventKind::ToolCall,
        json!({"id": 4, "name": "read_file", "arguments": 9}),
    ));
    assert_eq!(c.id, "");
    assert_eq!(c.detail, "");
    assert_eq!(c.arguments, "");
}

#[test]
fn an_unknown_result_meta_gives_empty_facts() {
    let payload = json!({"id": "x", "name": "read_file", "is_error": false, "duration_ms": 0,
                         "content": "ok", "meta": {"exit_code": 3, "total": 9}});
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone { facts, .. } => {
            let facts = facts.expect("the result had metadata");
            assert_eq!(facts.exit_code, None, "read_file reports no exit code");
            assert_eq!(facts.tests_total, None);
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_result_longer_than_its_preview_is_cut() {
    // The harness keeps up to 16,000 characters; the row previews 4,000 of them.
    let content = "x".repeat(10_000);
    let payload = json!({
        "id": "r", "name": "read_file", "is_error": false, "duration_ms": 1,
        "content": content, "meta": null
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone {
            preview,
            chars,
            cut,
            ..
        } => {
            assert_eq!(preview.chars().count(), 4000);
            assert_eq!(chars, 10_000);
            assert!(cut, "a preview shorter than the result is cut");
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn a_result_that_fits_its_preview_is_not_cut() {
    let payload = json!({
        "id": "r", "name": "read_file", "is_error": false, "duration_ms": 1,
        "content": "x".repeat(4000), "meta": null
    });
    match stored(EventKind::ToolResult, payload) {
        UiEvent::ToolDone { chars, cut, .. } => {
            assert_eq!(chars, 4000);
            assert!(!cut);
        }
        other => panic!("expected tool_done, got {other:?}"),
    }
}

#[test]
fn every_detail_is_cut_at_200_characters() {
    let long = "g".repeat(50_000);
    let args =
        json!({ "pattern": long, "path": format!("/Users/you/ab-fixtures/{}", "d".repeat(900)) });
    for name in ["grep", "read_file", "web_fetch"] {
        let payload = json!({"id": "x", "name": name, "arguments": args.to_string()});
        match stored(EventKind::ToolCall, payload) {
            UiEvent::ToolStarted { call, .. } => {
                assert!(
                    call.detail.chars().count() <= 200,
                    "{name} detail is {} characters",
                    call.detail.chars().count()
                );
            }
            other => panic!("expected tool_started, got {other:?}"),
        }
    }
}

#[test]
fn a_reply_takes_the_first_finish_call_whose_arguments_decode() {
    let payload = json!({
        "text": "", "reasoning": null, "elapsed_ms": 1,
        "tool_calls": [
            {"id": "f1", "name": "finish", "arguments": "{\"answer\":"},
            {"id": "f2", "name": "finish", "arguments": "{\"answer\":\"second\"}"}
        ],
        "usage": {"prompt": 1, "completion": 1, "reasoning": 0}
    });
    match stored(EventKind::ModelResponse, payload) {
        UiEvent::ModelReply { answer, .. } => assert_eq!(answer.as_deref(), Some("second")),
        other => panic!("expected model_reply, got {other:?}"),
    }
}

#[test]
fn a_result_with_no_metadata_has_no_facts_except_at_the_deadline() {
    let none = |name: &str, is_error: bool, content: &str| {
        let payload = json!({"id": "x", "name": name, "is_error": is_error, "duration_ms": 0,
                             "content": content, "meta": null});
        match stored(EventKind::ToolResult, payload) {
            UiEvent::ToolDone { facts, .. } => facts,
            other => panic!("expected tool_done, got {other:?}"),
        }
    };
    assert_eq!(
        none(
            "shell",
            true,
            "Refused: the user rejected this `shell` call."
        ),
        None
    );
    assert_eq!(none("read_file", false, "text"), None);
    let cut = none("shell", true, "interrupted: the run deadline passed");
    assert_eq!(cut, Some(labmate_app::ui_event::Facts::default()));
    // A stop that cut off a tool which wouldn't end ran too.
    let stopped = none("grep", true, "interrupted: the run was cancelled");
    assert_eq!(stopped, Some(labmate_app::ui_event::Facts::default()));
    assert_eq!(
        none("grep", false, "interrupted: the run was cancelled"),
        None
    );
    // The same words as a success are not a deadline.
    assert_eq!(
        none("shell", false, "interrupted: the run deadline passed"),
        None
    );
}

#[test]
fn a_shell_command_that_starts_with_blank_lines_shows_its_first_real_line() {
    let detail = |command: &str| {
        let args = json!({ "command": command }).to_string();
        only_call(stored(EventKind::ToolCall, call("s", "shell", &args))).detail
    };
    assert_eq!(detail("\n\ncargo test"), "cargo test");
    assert_eq!(detail("\n  \ncargo test\necho done"), "cargo test …");
    assert_eq!(detail("   \n"), "");
}

#[test]
fn a_command_that_started_but_could_not_be_waited_on_has_facts() {
    let done = |content: &str, is_error: bool| {
        let payload = json!({"id": "x", "name": "shell", "is_error": is_error, "duration_ms": 0,
                             "content": content, "meta": null});
        match stored(EventKind::ToolResult, payload) {
            UiEvent::ToolDone { facts, .. } => facts,
            other => panic!("expected tool_done, got {other:?}"),
        }
    };
    let empty = Some(labmate_app::ui_event::Facts::default());
    assert_eq!(done("failed waiting for command: Interrupted", true), empty);
    assert_eq!(
        done("run_tests: failed waiting for command: x", true),
        empty
    );
    // Only an error counts.
    assert_eq!(done("failed waiting for command: x", false), None);
}
