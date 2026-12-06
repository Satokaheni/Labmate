use lm_core::config::{load_harness, load_harness_with};
use std::path::{Path, PathBuf};

fn minimal_dir() -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let p = std::env::temp_dir().join(format!("lm-core-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(
        p.join("harness.toml"),
        "tools = [\"read_file\"]\nsystem_prompt = \"prompts/system.md\"\ndefault_model = \"qwen38-27b\"\n",
    )
    .unwrap();
    p
}

#[test]
fn harness_defaults_apply() {
    let h = load_harness(&minimal_dir()).unwrap();
    assert_eq!((h.max_iterations, h.deadline_s), (40, 600));
    assert_eq!((h.tool_result_chars, h.shell_timeout_s), (16000, 120));
    assert_eq!(h.searxng_url, "http://127.0.0.1:18080");
    assert_eq!((h.search_interval_ms, h.search_retry_ms), (1000, 5000));
}

#[test]
fn tool_output_max_chars_defaults_to_one_million() {
    let h = load_harness(&minimal_dir()).unwrap();
    assert_eq!(h.tool_output_max_chars, 1_000_000);
}

#[test]
fn shipped_harness_toml_loads() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config");
    let h = load_harness(&dir).unwrap();
    assert_eq!(h.default_model, "qwen38-27b");
    assert_eq!(h.tools.len(), 10);
    assert_eq!(h.system_prompt, PathBuf::from("prompts/system.md"));
    assert!(dir.join(&h.system_prompt).is_file());
    let prompt = std::fs::read_to_string(dir.join(&h.system_prompt)).unwrap();
    assert!(
        prompt.contains("{workspace}") && prompt.contains("{tools}") && prompt.contains("finish")
    );
}

#[test]
fn shipped_summary_prompt_has_the_fixed_sections() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config");
    let h = load_harness(&dir).unwrap();
    let text = std::fs::read_to_string(dir.join(&h.context.summary_prompt)).unwrap();
    let mut at = 0;
    for section in [
        "## Goal",
        "## Files changed",
        "## Tests",
        "## Sources",
        "## Done so far",
        "## Next step",
    ] {
        let i = text[at..]
            .find(section)
            .unwrap_or_else(|| panic!("{section} in order"));
        at += i + section.len();
    }
    for rule in [
        "Do not call any tools",
        "`URL — what it supports`",
        "Keep exact paths, URLs, commands and error messages",
        "at most 600 words",
    ] {
        assert!(text.contains(rule), "{rule}");
    }
    assert!(!h.prompt_rules.contains(&h.context.summary_prompt));
}

#[test]
fn missing_file_names_harness_toml() {
    let e = load_harness(Path::new("/nonexistent"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("harness.toml"), "{e}");
}

#[test]
fn bad_key_names_file() {
    let p = std::env::temp_dir().join(format!("lm-core-bad-{}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("harness.toml"), "max_iterations = \"x\"\n").unwrap();
    let e = load_harness(&p).unwrap_err().to_string();
    assert!(e.contains("harness.toml"), "{e}");
}

#[test]
fn unknown_key_is_rejected_with_its_name() {
    let p = std::env::temp_dir().join(format!("lm-core-unk-{}", std::process::id()));
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(
        p.join("harness.toml"),
        "tools = []\nsystem_prompt = \"p.md\"\ndefault_model = \"m\"\nbogus_key = 1\n",
    )
    .unwrap();
    let e = load_harness(&p).unwrap_err().to_string();
    assert!(e.contains("harness.toml") && e.contains("bogus_key"), "{e}");
}

fn sets(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn guards_default_on_when_table_missing() {
    let h = load_harness(&minimal_dir()).unwrap();
    let g = &h.guards;
    assert!(
        g.enabled
            && g.verification
            && g.deliverable
            && g.research
            && g.citations
            && g.loop_detection
    );
    assert_eq!((g.max_refusals, g.loop_repeat), (2, 3));
    assert_eq!(
        g.research_patterns,
        vec!["(?i)\\b(research|literature|papers?|sources?|summari[sz]e|recommend)".to_string()]
    );
    assert!(h.prompt_rules.is_empty());
}

#[test]
fn set_overrides_nested_guard_flag() {
    let h = load_harness_with(&minimal_dir(), &sets(&["guards.citations=false"])).unwrap();
    let g = &h.guards;
    assert!(!g.citations);
    assert!(g.enabled && g.verification && g.deliverable && g.research && g.loop_detection);
    assert_eq!((g.max_refusals, g.loop_repeat), (2, 3));
}

#[test]
fn set_replaces_prompt_rules_with_empty_list() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config");
    assert!(!load_harness(&dir).unwrap().prompt_rules.is_empty());
    let h = load_harness_with(&dir, &sets(&["prompt_rules=[]"])).unwrap();
    assert!(h.prompt_rules.is_empty());
}

#[test]
fn set_with_unknown_key_is_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.nope=true"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("nope"), "{e}");
}

#[test]
fn set_without_equals_is_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.citations"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("guards.citations"), "{e}");
}

#[test]
fn set_through_a_non_table_is_config_error() {
    let e = load_harness_with(
        &minimal_dir(),
        &sets(&["max_iterations=5", "max_iterations.x=1"]),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("max_iterations.x"), "{e}");
}

#[test]
fn set_with_bad_value_is_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.citations=maybe"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("guards.citations"), "{e}");
}

#[test]
fn bad_research_pattern_is_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.research_patterns=['(']"]))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("research_patterns") && e.contains("\"(\""),
        "{e}"
    );
}

#[test]
fn loop_repeat_below_two_is_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.loop_repeat=1"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("guards.loop_repeat"), "{e}");
    assert!(load_harness_with(&minimal_dir(), &sets(&["guards.loop_repeat=2"])).is_ok());
}

#[test]
fn failure_markers_default_and_override() {
    let h = load_harness(&minimal_dir()).unwrap();
    assert_eq!(h.guards.failure_markers.len(), 6);
    assert!(h.guards.failure_markers[0].contains("Traceback"));
    let h = load_harness_with(&minimal_dir(), &sets(&["guards.failure_markers=[]"])).unwrap();
    assert!(h.guards.failure_markers.is_empty());
}

#[test]
fn bad_marker_regex_is_a_config_error() {
    let e = load_harness_with(&minimal_dir(), &sets(&["guards.failure_markers=['(']"]))
        .unwrap_err()
        .to_string();
    assert!(e.contains("failure_markers") && e.contains("\"(\""), "{e}");
}

#[test]
fn context_defaults_and_set_overrides() {
    let d = minimal_dir();
    let h = load_harness(&d).unwrap();
    let c = &h.context;
    assert!(c.enabled);
    assert_eq!((c.compact_at, c.compact_to, c.keep_recent), (0.70, 0.45, 3));
    assert_eq!(c.summary_max_tokens, 2048);
    assert_eq!(c.summary_prompt, PathBuf::from("prompts/summary.md"));
    let sets = [
        "context.enabled=false".to_string(),
        "context.keep_recent=5".to_string(),
    ];
    let h = load_harness_with(&d, &sets).unwrap();
    assert!(!h.context.enabled);
    assert_eq!(h.context.keep_recent, 5);
}

#[test]
fn context_thresholds_must_satisfy_0_lt_to_lt_at_lt_1() {
    let d = minimal_dir();
    for bad in [
        ["context.compact_to=0.8"],
        ["context.compact_at=1.0"],
        ["context.compact_to=0.0"],
        ["context.compact_at=0.45"],
    ] {
        let e = load_harness_with(&d, &bad.map(String::from)).unwrap_err();
        assert!(
            e.to_string().contains("0 < compact_to < compact_at < 1"),
            "{bad:?}: {e}"
        );
    }
}
