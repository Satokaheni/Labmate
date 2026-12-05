#![allow(dead_code)]
use std::path::{Path, PathBuf};

use lm_model::config::{Auth, ModelConfig, Provider, Samplers};
use lm_model::{ChatRequest, Message, ToolSpec};

pub static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A scratch dir plus a wrapper script that points the fake at it.
pub struct Fake {
    pub dir: PathBuf,
    pub cmd: String,
}

impl Fake {
    pub fn new(mode: &str, reply: Option<&str>) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "lm-fake-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        if let Some(r) = reply {
            std::fs::write(dir.join("reply.json"), r).unwrap();
        }
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_claude.sh");
        let wrapper = dir.join("claude");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nFAKE_DIR='{}' FAKE_MODE='{}' exec '{}' \"$@\"\n",
                dir.display(),
                mode,
                fake.display()
            ),
        )
        .unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&wrapper)
            .status()
            .unwrap();
        Self {
            cmd: wrapper.display().to_string(),
            dir,
        }
    }
    pub fn read(&self, f: &str) -> String {
        std::fs::read_to_string(self.dir.join(f)).unwrap_or_default()
    }
}

pub fn cfg(cmd: &str) -> ModelConfig {
    ModelConfig {
        name: "m".into(),
        provider: Provider::ClaudeCli,
        base_url: String::new(),
        model_id: String::new(),
        auth: Auth::None,
        context_window: 32768,
        max_tokens: 8192,
        thinking_field: "thinking_budget_tokens".into(),
        turn_budget: 0,
        min_budget: 128,
        effort: Some("low".into()),
        cli_command: cmd.into(),
        cli_model: Some("haiku".into()),
        samplers: Samplers::default(),
        chat_template_kwargs: None,
        max_attempts: 3,
        request_timeout_s: 30,
    }
}

pub fn req(messages: Vec<Message>) -> ChatRequest {
    ChatRequest {
        messages,
        tools: vec![ToolSpec {
            name: "write_file".into(),
            description: "Write a file".into(),
            parameters: serde_json::json!({"type":"object"}),
        }],
    }
}

pub fn fixture() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_cli_real.json"),
    )
    .unwrap()
}
