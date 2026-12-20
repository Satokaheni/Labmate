//! The speed meter's engine half. The view measures frames; this writes one measurement to the
//! file named by `LABMATE_METER_OUT`, and nowhere else. It exists only when `LABMATE_REPLAY` has
//! `meter=1`: without it the command is an error that says so. The app also records when its
//! process started, as the first thing `main` does, and again once `env_path::fix` has run (the
//! login shell can take seconds). Both go in the file, so launch to first frame is a subtraction
//! and the shell's share of it can be seen.

use std::ffi::OsString;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::json;
use ts_rs::TS;

/// The most frame times one measurement may hold: a few minutes of frames at 60 per second.
pub const MAX_FRAMES: usize = 20_000;
/// The longest run label.
pub const MAX_LABEL: usize = 100;

const NOT_AVAILABLE: &str =
    "The speed meter isn't available: start Labmate with meter=1 in LABMATE_REPLAY.";

/// What the view measured in one run.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct Measurement {
    /// The run's name, for the file's reader.
    pub run: String,
    /// The time of each frame, in milliseconds.
    pub frame_ms: Vec<f64>,
    /// Whether the window was visible and focused for the whole run.
    pub visible: bool,
    pub focused: bool,
    /// When the first frame was drawn, and when the answer was complete: Unix time in
    /// milliseconds, the same clock as the process start.
    pub first_frame_at_ms: Option<f64>,
    pub answer_complete_at_ms: Option<f64>,
}

/// The two environment values the meter reads, passed in so tests never set them.
#[derive(Debug, Clone, Default)]
pub struct MeterEnv {
    pub replay: Option<String>,
    pub out: Option<OsString>,
}

impl MeterEnv {
    pub fn from_process() -> MeterEnv {
        MeterEnv {
            replay: std::env::var("LABMATE_REPLAY").ok(),
            out: std::env::var_os("LABMATE_METER_OUT"),
        }
    }
}

/// Whether `LABMATE_REPLAY` has `meter=1` as one of its `&`-separated parts.
pub fn enabled(replay: Option<&str>) -> bool {
    replay.is_some_and(|r| r.split('&').any(|part| part == "meter=1"))
}

/// The two marks taken at start-up, in Unix milliseconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct Starts {
    /// The first thing `main` does.
    pub process_ms: f64,
    /// Right after `env_path::fix`, which may wait for the login shell.
    pub env_fixed_ms: Option<f64>,
}

/// Checks the measurement and writes it, with the start-up marks, to the named file.
pub fn write(env: &MeterEnv, m: &Measurement, starts: Starts) -> Result<(), String> {
    if !enabled(env.replay.as_deref()) {
        return Err(NOT_AVAILABLE.into());
    }
    let out = env
        .out
        .as_ref()
        .filter(|p| !p.is_empty())
        .ok_or("LABMATE_METER_OUT names no file for the measurement.")?;
    check(m)?;
    let body = json!({
        "run": m.run,
        "frame_ms": m.frame_ms,
        "visible": m.visible,
        "focused": m.focused,
        "first_frame_at_ms": m.first_frame_at_ms,
        "answer_complete_at_ms": m.answer_complete_at_ms,
        "process_started_ms": starts.process_ms,
        "env_fixed_ms": starts.env_fixed_ms,
    });
    std::fs::write(out, format!("{body}\n")).map_err(|e| {
        eprintln!(
            "meter: cannot write {}: {e}",
            std::path::Path::new(out).display()
        );
        "The measurement couldn't be written.".to_string()
    })
}

fn check(m: &Measurement) -> Result<(), String> {
    if m.run.chars().count() > MAX_LABEL {
        return Err(format!(
            "The run's label is longer than {MAX_LABEL} characters."
        ));
    }
    if m.frame_ms.len() > MAX_FRAMES {
        return Err(format!("A measurement holds at most {MAX_FRAMES} frames."));
    }
    let numbers = m
        .frame_ms
        .iter()
        .chain(&m.first_frame_at_ms)
        .chain(&m.answer_complete_at_ms);
    if numbers.into_iter().any(|n| !n.is_finite() || *n < 0.0) {
        return Err("A measurement holds only finite, non-negative times.".into());
    }
    Ok(())
}

static PROCESS_START: OnceLock<f64> = OnceLock::new();
static ENV_FIXED: OnceLock<f64> = OnceLock::new();

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Records the process start (Unix milliseconds) at the first call and returns it. `main` calls it
/// first of all, and `run` again; the first call wins.
pub fn mark_process_start() -> f64 {
    *PROCESS_START.get_or_init(now_ms)
}

/// Records the time after `env_path::fix`, at the first call, and returns it.
pub fn mark_env_fixed() -> f64 {
    *ENV_FIXED.get_or_init(now_ms)
}

/// The marks taken so far. The process start is marked now if nothing has marked it.
pub fn starts() -> Starts {
    Starts {
        process_ms: mark_process_start(),
        env_fixed_ms: ENV_FIXED.get().copied(),
    }
}
