//! Run guards: checks on this run's own tool calls and answer text. They never call the model.

use std::path::Path;

use lm_tools::ToolOutput;
use regex::Regex;
use serde_json::Value;

use crate::config::GuardConfig;

/// File extensions the verification guard treats as code.
pub const CODE_EXTENSIONS: &[&str] = &[
    "py", "rs", "ts", "tsx", "js", "jsx", "go", "java", "cs", "c", "h", "cc", "cpp", "hpp", "rb",
    "sh",
];

const VERIFICATION: &str = "verification";

/// What the guards say about a final answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Send the message back to the model and let it continue.
    Refuse {
        guard: &'static str,
        message: String,
    },
    /// End the run as blocked.
    Block {
        guard: &'static str,
        reason: String,
    },
}

/// What the guards say about the tool calls so far (filled in by the loop guard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopSignal {
    Nudge(String),
    Stop(String),
}

/// Per-goal guard state. One value per goal.
pub struct Guards {
    cfg: GuardConfig,
    #[allow(dead_code)]
    goal: String,
    #[allow(dead_code)]
    workspace: std::path::PathBuf,
    /// Code files edited this goal, in order of first edit.
    edited: Vec<String>,
    verified: bool,
    refusals: u32,
    test_runner: Regex,
    interpreter: Regex,
}

impl Guards {
    pub fn new(cfg: &GuardConfig, goal: &str, workspace: &Path) -> Guards {
        Guards {
            cfg: cfg.clone(),
            goal: goal.to_string(),
            workspace: workspace.to_path_buf(),
            edited: Vec::new(),
            verified: false,
            refusals: 0,
            test_runner: Regex::new(
                r"(?i)\b(pytest|unittest|cargo\s+test|go\s+test|npm\s+test|dotnet\s+test)\b",
            )
            .expect("static regex"),
            interpreter: Regex::new(r"(?i)\b(python3?|node|ruby|cargo\s+run|go\s+run|bash|sh)\b")
                .expect("static regex"),
        }
    }

    /// Records a finished tool call (never `finish`). Returns a loop signal when the run is stuck.
    pub fn observe(&mut self, name: &str, args: &Value, out: &ToolOutput) -> Option<LoopSignal> {
        if !self.cfg.enabled {
            return None;
        }
        if self.cfg.verification {
            self.observe_verification(name, args, out);
        }
        None
    }

    fn observe_verification(&mut self, name: &str, args: &Value, out: &ToolOutput) {
        if out.is_error {
            return;
        }
        match name {
            "write_file" | "edit_file" => {
                let Some(path) = args.get("path").and_then(Value::as_str) else {
                    return;
                };
                if is_code(path) {
                    self.verified = false;
                    if !self.edited.iter().any(|p| p == path) {
                        self.edited.push(path.to_string());
                    }
                }
            }
            "run_tests" => {
                if !self.edited.is_empty() && out.meta["passed"] == Value::Bool(true) {
                    self.verified = true;
                }
            }
            "shell" => {
                if self.edited.is_empty() || out.meta["exit_code"].as_i64() != Some(0) {
                    return;
                }
                let Some(cmd) = args.get("command").and_then(Value::as_str) else {
                    return;
                };
                if self.test_runner.is_match(cmd)
                    || (self.interpreter.is_match(cmd) && self.names_edited_file(cmd))
                {
                    self.verified = true;
                }
            }
            _ => {}
        }
    }

    /// True when `cmd` mentions an edited file's name, or its stem as a whole word.
    fn names_edited_file(&self, cmd: &str) -> bool {
        self.edited.iter().any(|p| {
            let path = Path::new(p);
            let Some(file) = path.file_name().and_then(|f| f.to_str()) else {
                return false;
            };
            if cmd.contains(file) {
                return true;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                return false;
            };
            Regex::new(&format!(
                r"(?i)(^|[^A-Za-z0-9_]){}($|[^A-Za-z0-9_])",
                regex::escape(stem)
            ))
            .map(|re| re.is_match(cmd))
            .unwrap_or(false)
        })
    }

    /// Checks a final answer (from `finish` or a text-only reply). Counts a refusal when it refuses.
    pub fn check_finish(&mut self, _answer: &str) -> Verdict {
        if !self.cfg.enabled {
            return Verdict::Allow;
        }
        if self.cfg.verification && !self.edited.is_empty() && !self.verified {
            let files = self.edited.join(", ");
            if self.refusals >= self.cfg.max_refusals {
                return Verdict::Block {
                    guard: VERIFICATION,
                    reason: format!("code edits never verified: {files}"),
                };
            }
            self.refusals += 1;
            return Verdict::Refuse {
                guard: VERIFICATION,
                message: format!(
                    "Not finished: you edited {files}, but no test run or run of the edited code \
                     has passed since the last edit. Run the tests (run_tests) or run the edited \
                     code, then finish. If it cannot be verified, finish again and say so; the \
                     run will then end as blocked."
                ),
            };
        }
        Verdict::Allow
    }
}

fn is_code(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| CODE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}
