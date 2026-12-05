#![allow(dead_code)]
use std::path::{Path, PathBuf};

use lm_model::config::{Auth, ModelConfig, Provider, Samplers};
use lm_model::{ChatRequest, Message, ToolSpec};

/// A scratch dir plus a wrapper script that points the fake at it.
pub struct Fake {
    pub dir: PathBuf,
    pub cmd: String,
    /// Removes the scratch dir when the test is done.
    _guard: tempfile::TempDir,
}

impl Fake {
    pub fn new(mode: &str, reply: Option<&str>) -> Self {
        let guard = tempfile::Builder::new()
            .prefix("lm-fake-")
            .tempdir()
            .unwrap();
        let dir = guard.path().to_path_buf();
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
            _guard: guard,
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

/// The canned `claude -p --output-format json` reply. It is HAND-BUILT from the documented
/// shape, not a recording of a real call. Replace it with a recorded reply (and rename it back)
/// once the owner's CLI login is renewed and one tiny real call can be made.
pub fn fixture() -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_cli_handbuilt.json"),
    )
    .unwrap()
}
