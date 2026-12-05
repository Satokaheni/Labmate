use lm_core::config::load_harness;
use std::path::{Path, PathBuf};

fn minimal_dir() -> PathBuf {
    let p = std::env::temp_dir().join(format!("lm-core-test-{}", std::process::id()));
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
