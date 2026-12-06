use lm_model::config::{Auth, ModelConfig, Provider, load_models};
use std::path::{Path, PathBuf};

fn shipped(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../config")
        .join(name)
}

fn toml_with(body: &str) -> (tempdir::Dir, PathBuf) {
    let d = tempdir::Dir::new();
    let p = d.0.join("models.toml");
    std::fs::write(&p, format!("[m]\n{body}\n")).unwrap();
    (d, p)
}

mod tempdir {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    pub struct Dir(pub PathBuf);
    impl Dir {
        pub fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "lm-model-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::SeqCst)
            ));
            std::fs::create_dir_all(&p).unwrap();
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

fn qwen() -> ModelConfig {
    load_models(&shipped("models.toml")).unwrap()["qwen38-27b"].clone()
}

#[test]
fn loads_the_shipped_models_toml() {
    let m = load_models(&shipped("models.toml")).unwrap();
    assert_eq!(m.len(), 4);
    assert_eq!(m["qwen38-27b"].thinking_field, "thinking_budget_tokens");
}

#[test]
fn shipped_values_match_the_brief() {
    let m = load_models(&shipped("models.toml")).unwrap();
    let q = &m["qwen38-27b"];
    assert_eq!(q.provider, Provider::OpenAi);
    assert_eq!(q.base_url, "http://127.0.0.1:18000/v1");
    assert_eq!(
        q.auth,
        Auth::ApiKey {
            value: "not-needed".into()
        }
    );
    assert_eq!((q.context_window, q.max_tokens), (65536, 8192));
    assert_eq!(q.samplers.temperature, Some(1.0));
    assert_eq!(q.samplers.top_p, Some(0.95));
    assert_eq!(q.samplers.top_k, Some(20));
    assert_eq!(m["gemma4-26b-a4b"].samplers.top_k, Some(64));
    let h = &m["claude-code-haiku"];
    assert_eq!(h.provider, Provider::ClaudeCli);
    assert_eq!(h.cli_model.as_deref(), Some("haiku"));
    assert_eq!(h.effort.as_deref(), Some("low"));
    assert_eq!(h.cli_command, "claude");
    assert_eq!(h.base_url, "");
    assert_eq!(h.model_id, "claude-code-haiku");
    assert_eq!(h.auth, Auth::None);
    assert_eq!(m["claude-code-opus"].cli_model.as_deref(), Some("opus"));
    assert_eq!((q.max_attempts, q.request_timeout_s), (3, 600));
}

#[test]
fn effective_budget_respects_floor() {
    let mut c = qwen();
    c.turn_budget = 0;
    c.min_budget = 128;
    assert_eq!(c.effective_budget(), 128);
    c.turn_budget = 500;
    assert_eq!(c.effective_budget(), 500);
}

#[test]
fn summary_budget_defaults_to_zero() {
    let (_d, p) =
        toml_with("provider='openai'\nbase_url='http://x/v1'\ncontext_window=1000\nmin_budget=128");
    let m = &load_models(&p).unwrap()["m"];
    assert_eq!(m.summary_budget, 0);
    // The summary call never goes below the model's floor.
    assert_eq!(m.effective_summary_budget(), 128);
    let (_d, p) = toml_with(
        "provider='openai'\nbase_url='http://x/v1'\ncontext_window=1000\nmin_budget=128\nsummary_budget=512",
    );
    let m = &load_models(&p).unwrap()["m"];
    assert_eq!(m.summary_budget, 512);
    assert_eq!(m.effective_summary_budget(), 512);
}

#[test]
fn claude_cli_with_samplers_is_rejected() {
    let (_d, p) =
        toml_with("context_window=1000\nprovider='claude_cli'\nsamplers={temperature=1.0}");
    let e = load_models(&p).unwrap_err().to_string();
    assert!(
        e.contains("models.toml") && e.contains("[m]") && e.contains("samplers"),
        "{e}"
    );
}

#[test]
fn claude_cli_effort_must_be_known() {
    let (_d, p) = toml_with("context_window=1000\nprovider='claude_cli'\neffort='huge'");
    let e = load_models(&p).unwrap_err().to_string();
    assert!(e.contains("effort") && e.contains("[m]"), "{e}");
}

#[test]
fn openai_requires_base_url() {
    let (_d, p) = toml_with("provider='openai'\ncontext_window=1000");
    assert!(
        load_models(&p)
            .unwrap_err()
            .to_string()
            .contains("base_url")
    );
}

#[test]
fn auth_env_and_defaults() {
    let (_d, p) = toml_with(
        "provider='openai'\nbase_url='http://x/v1'\ncontext_window=1000\nauth={api_key_env='K'}",
    );
    let m = load_models(&p).unwrap();
    assert_eq!(m["m"].auth, Auth::ApiKeyEnv { var: "K".into() });
    assert_eq!(m["m"].model_id, "m");
    assert_eq!(m["m"].max_tokens, 8192);
}

#[test]
fn missing_file_names_path() {
    let e = load_models(Path::new("/nonexistent/models.toml"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("models.toml"), "{e}");
}

const OAI: &str = "provider='openai'\nbase_url='http://x/v1'\ncontext_window=1000\n";
const CLI: &str = "provider='claude_cli'\ncontext_window=1000\neffort='low'\n";

fn err_of(body: &str) -> String {
    let (_d, p) = toml_with(body);
    load_models(&p).unwrap_err().to_string()
}

fn assert_names(e: &str, key: &str) {
    assert!(
        e.contains("models.toml") && e.contains("[m]") && e.contains(key),
        "{e}"
    );
}

#[test]
fn valid_fixtures_load() {
    for body in [OAI, CLI] {
        let (_d, p) = toml_with(body);
        load_models(&p).unwrap();
    }
}

#[test]
fn empty_model_id_is_rejected() {
    assert_names(&err_of(&format!("{OAI}model_id=''")), "model_id");
}

#[test]
fn empty_thinking_field_is_rejected() {
    assert_names(
        &err_of(&format!("{OAI}thinking_field=''")),
        "thinking_field",
    );
}

#[test]
fn empty_cli_command_is_rejected() {
    assert_names(&err_of(&format!("{CLI}cli_command=''")), "cli_command");
}

#[test]
fn zero_max_tokens_is_rejected() {
    assert_names(&err_of(&format!("{OAI}max_tokens=0")), "max_tokens");
}

#[test]
fn zero_max_attempts_is_rejected() {
    assert_names(&err_of(&format!("{OAI}max_attempts=0")), "max_attempts");
}

#[test]
fn zero_request_timeout_is_rejected() {
    assert_names(
        &err_of(&format!("{OAI}request_timeout_s=0")),
        "request_timeout_s",
    );
}

#[test]
fn claude_cli_requires_effort() {
    let e = err_of("provider='claude_cli'\ncontext_window=1000");
    assert_names(&e, "effort");
}

#[test]
fn unknown_key_is_rejected_with_its_name() {
    let e = err_of(&format!("{OAI}bogus_key=1"));
    assert!(e.contains("models.toml") && e.contains("bogus_key"), "{e}");
}

#[test]
fn empty_auth_is_rejected() {
    assert_names(&err_of(&format!("{OAI}auth={{}}")), "auth");
}

#[test]
fn auth_with_both_keys_is_rejected() {
    assert_names(
        &err_of(&format!("{OAI}auth={{api_key='a', api_key_env='B'}}")),
        "auth",
    );
}

#[test]
fn openai_with_effort_is_rejected() {
    assert_names(&err_of(&format!("{OAI}effort='low'")), "effort");
}

#[test]
fn claude_cli_with_auth_is_rejected() {
    assert_names(&err_of(&format!("{CLI}auth={{api_key='a'}}")), "auth");
}

#[test]
fn chat_template_kwargs_converts_to_json() {
    let (_d, p) = toml_with(&format!(
        "{OAI}chat_template_kwargs={{enable_thinking=true, n=3, s='x'}}"
    ));
    let m = load_models(&p).unwrap();
    assert_eq!(
        m["m"].chat_template_kwargs,
        Some(serde_json::json!({"enable_thinking": true, "n": 3, "s": "x"}))
    );
}

#[test]
fn fingerprint_covers_settings_but_never_secrets() {
    let mut a = qwen();
    a.auth = Auth::ApiKey {
        value: "sk-very-secret-value".into(),
    };
    let base = a.fingerprint();
    assert!(!base.contains("sk-very-secret-value"), "{base}");
    assert!(base.contains("8192") || base.contains(&a.max_tokens.to_string()));

    let mut other_key = a.clone();
    other_key.auth = Auth::ApiKey {
        value: "a-different-secret".into(),
    };
    assert_eq!(
        other_key.fingerprint(),
        base,
        "secret values must not matter"
    );

    let mut b = a.clone();
    b.max_tokens += 1;
    assert_ne!(b.fingerprint(), base);
    let mut c = a.clone();
    c.samplers.temperature = Some(0.123);
    assert_ne!(c.fingerprint(), base);
    let mut d = a.clone();
    d.min_budget += 7;
    assert_ne!(d.fingerprint(), base);
    let mut e = a.clone();
    e.base_url.push('x');
    assert_ne!(e.fingerprint(), base);
    let mut f = a.clone();
    f.summary_budget += 1;
    assert_ne!(f.fingerprint(), base);
}
