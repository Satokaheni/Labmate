use std::fs;
use std::path::Path;

use lm_core::keep::KeptFiles;
use lm_tools::{ToolOutput, numbered};
use serde_json::json;
use tempfile::tempdir;

fn put(ws: &Path, rel: &str, text: &str) {
    let p = ws.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn edit(k: &mut KeptFiles, path: &str, changed: bool, error: bool) {
    let mut out = ToolOutput::ok("done");
    out.is_error = error;
    out.meta = json!({ "changed": changed });
    k.observe("e", "edit_file", &json!({"path": path}), &out, "done");
}

fn strs(v: Vec<String>) -> Vec<String> {
    v
}

#[test]
fn goal_named_existing_files_are_kept_in_goal_order() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    put(ws, "brief.md", "x\n");
    put(ws, "src/a.rs", "y\n");
    let goal = format!("Read {}/brief.md first, then fix src/a.rs.", ws.display());
    let k = KeptFiles::new(&goal, ws);
    assert_eq!(strs(k.paths()), ["brief.md", "src/a.rs"]);
}

#[test]
fn mentions_that_are_not_existing_workspace_files_are_not_kept() {
    let outer = tempdir().unwrap();
    let ws = outer.path().join("ws");
    fs::create_dir_all(ws.join("notes.md")).unwrap();
    fs::write(outer.path().join("outside.rs"), "x").unwrap();
    let k = KeptFiles::new("Do new.rs and ../outside.rs and notes.md", &ws);
    assert!(k.paths().is_empty());
}

#[test]
fn changed_files_follow_named_most_recent_first() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    put(ws, "brief.md", "x\n");
    let mut k = KeptFiles::new("Read brief.md", ws);
    edit(&mut k, "a.rs", true, false);
    edit(&mut k, "b.rs", true, false);
    edit(&mut k, "a.rs", true, false);
    edit(&mut k, "d.rs", false, false);
    edit(&mut k, "c.rs", true, true);
    assert_eq!(strs(k.paths()), ["brief.md", "a.rs", "b.rs"]);
}

#[test]
fn block_holds_current_numbered_text() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    put(ws, "brief.md", "line one\nline two\n");
    let k = KeptFiles::new("Read brief.md", ws);
    let b = k.block(&[], 100_000);
    assert!(
        b.text
            .contains("[kept file: brief.md, 2 lines]\n     1\tline one\n     2\tline two")
    );
    assert!(
        b.text
            .starts_with("Kept files: the harness keeps a current copy")
    );
    let n = numbered("line one\nline two\n", 1, usize::MAX)
        .chars()
        .count();
    assert_eq!(b.kept, [("brief.md".to_string(), n)]);
    assert!(b.listed.is_empty());
    assert!(!b.text.contains("Not kept"));
}

#[test]
fn block_lists_files_over_the_budget_by_path() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    put(ws, "big.rs", &"x".repeat(40_000));
    put(ws, "small.md", "tiny\n");
    let k = KeptFiles::new("Fix big.rs then small.md", ws);
    let b = k.block(&[], 1_000);
    assert_eq!(b.listed.len(), 1);
    assert_eq!(b.listed[0].0, "big.rs");
    assert_eq!(b.kept.len(), 1);
    assert_eq!(b.kept[0].0, "small.md");
    assert!(
        b.text
            .contains("Not kept (over the keep budget; read it when you need it): big.rs (")
    );
}

#[test]
fn block_skips_a_file_whose_whole_current_read_is_recent() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    let text = "one\ntwo\nthree\n";
    put(ws, "brief.md", text);
    let mut k = KeptFiles::new("Read brief.md", ws);
    let args = json!({"path": "brief.md"});
    let whole = numbered(text, 1, usize::MAX);
    k.observe(
        "c1",
        "read_file",
        &args,
        &ToolOutput::ok(whole.clone()),
        &whole,
    );
    let b = k.block(&["c1".into()], 100_000);
    assert!(b.kept.is_empty() && b.listed.is_empty());

    put(ws, "brief.md", "one\nCHANGED\nthree\n");
    let b = k.block(&["c1".into()], 100_000);
    assert_eq!(b.kept.len(), 1);

    // A ranged read never causes a skip.
    let mut k = KeptFiles::new("Read brief.md", ws);
    let part = numbered("one\nCHANGED\nthree\n", 2, 1);
    k.observe(
        "c2",
        "read_file",
        &args,
        &ToolOutput::ok(part.clone()),
        &part,
    );
    assert_eq!(k.block(&["c2".into()], 100_000).kept.len(), 1);
}

#[test]
fn a_kept_file_deleted_mid_run_is_left_out() {
    let dir = tempdir().unwrap();
    let ws = dir.path();
    put(ws, "brief.md", "x\n");
    let k = KeptFiles::new("Read brief.md", ws);
    fs::remove_file(ws.join("brief.md")).unwrap();
    let b = k.block(&[], 100_000);
    assert!(b.kept.is_empty() && b.listed.is_empty());
    assert_eq!(b.text, "");
}

#[test]
fn no_kept_files_gives_an_empty_block() {
    let dir = tempdir().unwrap();
    let k = KeptFiles::new("Do something", dir.path());
    let b = k.block(&[], 100_000);
    assert_eq!(b.text, "");
    assert!(b.kept.is_empty() && b.listed.is_empty());
}
