use std::path::Path;

use lm_core::config::GuardConfig;
use lm_core::guards::{Guards, Verdict};
use lm_tools::ToolOutput;
use serde_json::{Value, json};

fn guards(cfg: GuardConfig) -> Guards {
    Guards::new(&cfg, "goal", Path::new("/tmp/ws"))
}

fn write(g: &mut Guards, path: &str) {
    let out = ToolOutput::ok("wrote");
    g.observe("write_file", &json!({"path": path, "content": "x"}), &out);
}

fn tests_run(g: &mut Guards, passed: bool) {
    let out = ToolOutput::ok("ran").with_meta(json!({"passed": passed, "exit_code": 0}));
    g.observe("run_tests", &json!({}), &out);
}

fn shell(g: &mut Guards, command: &str, exit_code: Value) {
    let out = ToolOutput::ok("out").with_meta(json!({"exit_code": exit_code, "timed_out": false}));
    g.observe("shell", &json!({"command": command}), &out);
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
        g.observe("write_file", &json!({"path": "b.py"}), &ToolOutput::ok(""))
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
        "Not finished: you edited a.py, src/b.rs, but no test run or run of the edited code has passed since the last edit. Run the tests (run_tests) or run the edited code, then finish. If it cannot be verified, finish again and say so; the run will then end as blocked."
    );
    assert!(refused(&g.check_finish("x")));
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
