//! Harness configuration (`harness.toml`) loading.

use std::path::{Path, PathBuf};

use crate::permissions::PermissionMode;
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
    /// Ceiling each tool caps its own output at; the event log keeps up to this much.
    #[serde(default = "d_tool_output_max_chars")]
    pub tool_output_max_chars: usize,
    #[serde(default = "d_shell_timeout_s")]
    pub shell_timeout_s: u64,
    #[serde(default = "d_searxng_url")]
    pub searxng_url: String,
    /// Minimum milliseconds between two `web_search` requests.
    #[serde(default = "d_search_interval_ms")]
    pub search_interval_ms: u64,
    /// Milliseconds to wait before the one retry of a failed `web_search`.
    #[serde(default = "d_search_retry_ms")]
    pub search_retry_ms: u64,
    pub tools: Vec<String>,
    pub system_prompt: PathBuf,
    pub default_model: String,
    #[serde(default)]
    pub guards: GuardConfig,
    #[serde(default)]
    pub context: ContextConfig,
    /// Extra system-prompt files (relative to the config dir), appended in order.
    #[serde(default)]
    pub prompt_rules: Vec<PathBuf>,
    /// The permission mode for runs given no `--permission`; unset, the command decides.
    #[serde(default)]
    pub permission_mode: Option<PermissionMode>,
}

/// Switches and limits for the run guards. Every guard defaults to on.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GuardConfig {
    pub enabled: bool,
    pub verification: bool,
    pub deliverable: bool,
    pub research: bool,
    pub citations: bool,
    pub loop_detection: bool,
    /// Refuse an edit or overwrite of an existing file the model has not read since it changed.
    pub read_before_edit: bool,
    /// Refuse once an edit to an existing file the goal does not name.
    pub scope: bool,
    pub max_refusals: u32,
    pub loop_repeat: u32,
    pub research_patterns: Vec<String>,
    /// Regexes that, found in the output of a `shell` run that exited 0, stop it counting as a
    /// verification. A match starting with `0 ` (a zero count) is ignored. Empty turns this off.
    pub failure_markers: Vec<String>,
}

impl Default for GuardConfig {
    fn default() -> Self {
        GuardConfig {
            enabled: true,
            verification: true,
            deliverable: true,
            research: true,
            citations: true,
            loop_detection: true,
            read_before_edit: true,
            scope: true,
            max_refusals: 2,
            loop_repeat: 3,
            research_patterns: vec![
                "(?i)\\b(research|literature|papers?|sources?|summari[sz]e|recommend)".into(),
            ],
            failure_markers: vec![
                r"Traceback \(most recent call last\)".into(),
                r"(?i)\b\d* ?tests? failed\b".into(),
                r"(?m)^FAILED\b".into(),
                r"(?i)\b\d+ failed\b".into(),
                r"test result: FAILED".into(),
                r"panicked at".into(),
            ],
        }
    }
}

/// Keeping the prompt under the model's context window (see `context.rs`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextConfig {
    /// `false` sends history unchanged and never estimates its size.
    pub enabled: bool,
    /// Fraction of the prompt room (`context_window - max_tokens`) at which compaction starts.
    pub compact_at: f64,
    /// Fraction of the prompt room that compaction aims for.
    pub compact_to: f64,
    /// The last this-many tool results are never masked.
    pub keep_recent: usize,
    /// `read_file` and `read_symbol` results shorter than this are never masked.
    pub min_read_chars: usize,
    /// Keep the task's own files (goal-named, then changed) in the context note.
    pub keep_files: bool,
    /// Fraction of the prompt room the kept files may use.
    pub keep_files_share: f64,
    /// Token cap of the stage 2 summary call.
    pub summary_max_tokens: u32,
    /// Prompt file for the stage 2 summary call (relative to the config dir).
    pub summary_prompt: PathBuf,
}

impl Default for ContextConfig {
    fn default() -> Self {
        ContextConfig {
            enabled: true,
            compact_at: 0.70,
            compact_to: 0.45,
            keep_recent: 3,
            min_read_chars: 2000,
            keep_files: true,
            keep_files_share: 0.30,
            summary_max_tokens: 2048,
            summary_prompt: PathBuf::from("prompts/summary.md"),
        }
    }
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
fn d_tool_output_max_chars() -> usize {
    1_000_000
}
fn d_shell_timeout_s() -> u64 {
    120
}
fn d_search_interval_ms() -> u64 {
    1000
}
fn d_search_retry_ms() -> u64 {
    5000
}
fn d_searxng_url() -> String {
    "http://127.0.0.1:8888".into()
}

/// Load `<dir>/harness.toml`.
pub fn load_harness(dir: &Path) -> Result<HarnessConfig, ConfigError> {
    load_harness_with(dir, &[])
}

/// Load `<dir>/harness.toml`, then apply each `KEY=VALUE` override (a dotted key path; the
/// value is a TOML value) before deserializing.
pub fn load_harness_with(dir: &Path, sets: &[String]) -> Result<HarnessConfig, ConfigError> {
    let path = dir.join("harness.toml");
    let file = file_label(&path);
    let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
        file: file.clone(),
        source,
    })?;
    let mut table: toml::Table = toml::from_str(&text).map_err(|source| ConfigError::Parse {
        file: file.clone(),
        source,
    })?;
    for set in sets {
        apply_set(&mut table, set, &file)?;
    }
    let cfg: HarnessConfig =
        toml::Value::Table(table)
            .try_into()
            .map_err(|source| ConfigError::Parse {
                file: file.clone(),
                source,
            })?;
    for p in &cfg.guards.research_patterns {
        if let Err(e) = regex::Regex::new(p) {
            return Err(ConfigError::Invalid {
                file,
                message: format!("guards.research_patterns: invalid regex {p:?}: {e}"),
            });
        }
    }
    for p in &cfg.guards.failure_markers {
        if let Err(e) = regex::Regex::new(p) {
            return Err(ConfigError::Invalid {
                file,
                message: format!("guards.failure_markers: invalid regex {p:?}: {e}"),
            });
        }
    }
    if cfg.guards.loop_repeat < 2 {
        return Err(ConfigError::Invalid {
            file,
            message: format!(
                "guards.loop_repeat must be at least 2, got {}",
                cfg.guards.loop_repeat
            ),
        });
    }
    let c = &cfg.context;
    if !(0.0 < c.compact_to && c.compact_to < c.compact_at && c.compact_at < 1.0) {
        return Err(ConfigError::Invalid {
            file,
            message: format!(
                "context: need 0 < compact_to < compact_at < 1, got compact_to = {} and compact_at = {}",
                c.compact_to, c.compact_at
            ),
        });
    }
    if !(0.0 <= c.keep_files_share && c.keep_files_share < c.compact_to) {
        return Err(ConfigError::Invalid {
            file,
            message: format!(
                "context: need 0 <= keep_files_share < compact_to, got keep_files_share = {} and compact_to = {}",
                c.keep_files_share, c.compact_to
            ),
        });
    }
    Ok(cfg)
}

fn apply_set(table: &mut toml::Table, set: &str, file: &str) -> Result<(), ConfigError> {
    let bad = |message: String| ConfigError::Invalid {
        file: file.to_string(),
        message,
    };
    let (key, raw) = set
        .split_once('=')
        .ok_or_else(|| bad(format!("--set {set:?}: expected KEY=VALUE")))?;
    let key = key.trim();
    let parts: Vec<&str> = key.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(bad(format!("--set {set:?}: empty key segment")));
    }
    let mut v: toml::Table = toml::from_str(&format!("v = {}", raw.trim()))
        .map_err(|e| bad(format!("--set {key}: bad value {:?}: {e}", raw.trim())))?;
    let value = v.remove("v").expect("parsed `v = ...`");
    let (last, parents) = parts.split_last().expect("non-empty");
    let mut cur = table;
    for (i, part) in parents.iter().enumerate() {
        let entry = cur
            .entry(part.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        cur = entry.as_table_mut().ok_or_else(|| {
            bad(format!(
                "--set {key}: {} is not a table",
                parts[..=i].join(".")
            ))
        })?;
    }
    cur.insert(last.to_string(), value);
    Ok(())
}
