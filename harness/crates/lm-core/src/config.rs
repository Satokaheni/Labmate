//! Harness configuration (`harness.toml`) loading.

use std::path::{Path, PathBuf};

use lm_model::config::{ConfigError, file_label};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    #[serde(default = "d_max_iterations")]
    pub max_iterations: u32,
    #[serde(default = "d_deadline_s")]
    pub deadline_s: u64,
    #[serde(default = "d_tool_result_chars")]
    pub tool_result_chars: usize,
    #[serde(default = "d_shell_timeout_s")]
    pub shell_timeout_s: u64,
    #[serde(default = "d_searxng_url")]
    pub searxng_url: String,
    pub tools: Vec<String>,
    pub system_prompt: PathBuf,
    pub default_model: String,
}

fn d_max_iterations() -> u32 {
    40
}
fn d_deadline_s() -> u64 {
    600
}
fn d_tool_result_chars() -> usize {
    16000
}
fn d_shell_timeout_s() -> u64 {
    120
}
fn d_searxng_url() -> String {
    "http://127.0.0.1:18080".into()
}

/// Load `<dir>/harness.toml`.
pub fn load_harness(dir: &Path) -> Result<HarnessConfig, ConfigError> {
    let path = dir.join("harness.toml");
    let file = file_label(&path);
    let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
        file: file.clone(),
        source,
    })?;
    toml::from_str(&text).map_err(|source| ConfigError::Parse { file, source })
}
