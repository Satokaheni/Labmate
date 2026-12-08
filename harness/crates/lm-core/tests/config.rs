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
    assert_eq!(h.searxng_url, "http://127.0.0.1:8888");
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
    assert_eq!(h.tools.len(), 12);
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

fn shipped_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config")
}

#[test]
fn shipped_config_has_every_s3_switch_on() {
    let dir = shipped_dir();
    let h = load_harness(&dir).unwrap();
    assert!(h.context.enabled);
    assert_eq!(
        (
            h.context.compact_at,
            h.context.compact_to,
            h.context.keep_recent
        ),
        (0.70, 0.45, 3)
    );
    assert!(h.context.keep_files);
    assert_eq!(h.context.keep_files_share, 0.30);
    assert!(h.guards.enabled && h.guards.read_before_edit && h.guards.scope);
    assert_eq!(
        h.guards.failure_markers,
        lm_core::config::GuardConfig::default().failure_markers
    );
    assert!(h.tools.iter().any(|t| t == "find_symbol"));
    assert!(h.tools.iter().any(|t| t == "read_symbol"));
    assert_eq!((h.search_interval_ms, h.search_retry_ms), (1000, 5000));
    assert_eq!(h.searxng_url, "http://127.0.0.1:8888");

    // Written out, not left to the serde defaults, so the file shows what S3 measures.
    let raw: toml::Table =
        toml::from_str(&std::fs::read_to_string(dir.join("harness.toml")).unwrap()).unwrap();
    for key in [
        "search_interval_ms",
        "search_retry_ms",
        "tool_output_max_chars",
    ] {
        assert!(raw.contains_key(key), "{key}");
    }
    let guards = raw["guards"].as_table().unwrap();
    for key in ["read_before_edit", "scope", "failure_markers"] {
        assert!(guards.contains_key(key), "guards.{key}");
    }
    let context = raw["context"].as_table().unwrap();
    for key in [
        "enabled",
        "compact_at",
        "compact_to",
        "keep_recent",
        "min_read_chars",
        "summary_max_tokens",
        "summary_prompt",
    ] {
        assert!(context.contains_key(key), "context.{key}");
    }
}

#[test]
fn fallback_prompt_rules_ship_switched_off() {
    let dir = shipped_dir();
    let h = load_harness(&dir).unwrap();
    for (file, text) in [
        (
            "prompts/fail_loudly.md",
            "When you check code with your own script, let failures fail: use bare assert statements and do not catch the exceptions they raise, so a failing check exits non-zero.",
        ),
        (
            "prompts/scope.md",
            "Change only what the goal asks for. If you notice other problems, mention them in your answer instead of fixing them.",
        ),
    ] {
        let got = std::fs::read_to_string(dir.join(file)).unwrap();
        assert_eq!(got.trim_end(), text, "{file}");
        assert!(!h.prompt_rules.contains(&PathBuf::from(file)), "{file}");
    }
    // Switching one on is a `--set` away.
    let on = load_harness_with(
        &dir,
        &sets(&["prompt_rules=['prompts/cite_sources.md', 'prompts/scope.md']"]),
    )
    .unwrap();
    assert!(on.prompt_rules.contains(&PathBuf::from("prompts/scope.md")));
}

#[test]
fn shipped_models_set_summary_budget() {
    let path = shipped_dir().join("models.toml");
    let models = lm_model::config::load_models(&path).unwrap();
    let raw: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for (name, table) in &raw {
        assert!(
            table.as_table().unwrap().contains_key("summary_budget"),
            "[{name}] summary_budget"
        );
        assert_eq!(models[name].summary_budget, 0, "[{name}]");
    }
}

fn bench_plans() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/plans")
}

/// A sets file's lines, as `bench/labbench/matrix.py` reads them (blank and `#` lines skipped).
fn sets_file_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

#[test]
fn s2_config_sets_restore_the_s2_config() {
    let h = load_harness_with(
        &shipped_dir(),
        &sets_file_lines(&bench_plans().join("s2-config.sets")),
    )
    .unwrap();
    assert!(!h.context.enabled);
    assert!(!h.guards.read_before_edit && !h.guards.scope);
    assert!(h.guards.failure_markers.is_empty());
    // S2's tools capped their own output at the history cap, so `shell` kept the head and
    // tail of each stream instead of the head and tail of both together.
    assert_eq!(h.tool_output_max_chars, 16_000);
    assert_eq!(h.tool_output_max_chars, h.tool_result_chars);
    assert_eq!(
        h.tools,
        [
            "read_file",
            "write_file",
            "edit_file",
            "list_dir",
            "glob",
            "grep",
            "shell",
            "run_tests",
            "web_search",
            "web_fetch"
        ]
    );
    // S2's own guards and prompt rule stay as shipped.
    let g = &h.guards;
    assert!(
        g.enabled
            && g.verification
            && g.deliverable
            && g.research
            && g.citations
            && g.loop_detection
    );
    assert_eq!(h.prompt_rules, [PathBuf::from("prompts/cite_sources.md")]);
}

#[test]
fn every_plan_arm_loads_with_the_shipped_config() {
    let models = lm_model::config::load_models(&shipped_dir().join("models.toml")).unwrap();
    let mut seen = 0;
    for entry in std::fs::read_dir(bench_plans()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let plan: toml::Table = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let model = plan["model"].as_str().unwrap();
        assert!(models.contains_key(model), "{}: {model}", path.display());
        for arm in plan["arm"].as_array().unwrap() {
            let mut sets = match arm.get("sets_file") {
                Some(f) => sets_file_lines(&bench_plans().join(f.as_str().unwrap())),
                None => Vec::new(),
            };
            for s in arm
                .get("sets")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
            {
                sets.push(s.as_str().unwrap().to_string());
            }
            if let Err(e) = load_harness_with(&shipped_dir(), &sets) {
                panic!("{} arm {}: {e}", path.display(), arm["name"]);
            }
            seen += 1;
        }
    }
    assert!(seen >= 13, "{seen} arms");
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
fn context_min_read_chars_defaults_and_parses() {
    let d = minimal_dir();
    assert_eq!(load_harness(&d).unwrap().context.min_read_chars, 2000);
    let sets = ["context.min_read_chars=500".to_string()];
    assert_eq!(
        load_harness_with(&d, &sets).unwrap().context.min_read_chars,
        500
    );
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

#[test]
fn context_keep_files_defaults_and_validation() {
    let d = minimal_dir();
    let c = load_harness(&d).unwrap().context;
    assert_eq!((c.keep_files, c.keep_files_share), (true, 0.30));
    let load = |v: &str| load_harness_with(&d, &[format!("context.keep_files_share={v}")]);
    let e = load("0.45").unwrap_err();
    assert!(
        e.to_string().contains(
            "context: need 0 <= keep_files_share < compact_to, got keep_files_share = 0.45 and compact_to = 0.45"
        ),
        "{e}"
    );
    assert!(load("-0.1").is_err());
    assert_eq!(load("0.0").unwrap().context.keep_files_share, 0.0);
}

#[test]
fn permission_mode_parses() {
    use lm_core::permissions::PermissionMode;
    let dir = minimal_dir();
    let path = dir.join("harness.toml");
    let base = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("{base}permission_mode = \"read-only\"\n")).unwrap();
    let h = load_harness(&dir).unwrap();
    assert_eq!(h.permission_mode, Some(PermissionMode::ReadOnly));

    std::fs::write(&path, format!("{base}permission_mode = \"admin\"\n")).unwrap();
    let err = load_harness(&dir).unwrap_err().to_string();
    for mode in ["read-only", "workspace-write", "full-access"] {
        assert!(err.contains(mode), "{err}");
    }
}
