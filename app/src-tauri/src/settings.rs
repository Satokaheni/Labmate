//! The app's settings: `settings.json` in the app's config folder. Every read and write holds one
//! lock, so two saves at once cannot share a temporary file, and a read cannot move a file a
//! save is writing. A save writes a unique temporary file and renames it over the old one, and
//! keeps any field a newer version wrote. A file that is not UTF-8 or not a JSON object is moved
//! to `settings.json.bad`; a field of the wrong type is defaulted on its own.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use lm_core::setup::config_dir;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

pub const FILE: &str = "settings.json";

/// The theme names the view may save.
pub const THEMES: [&str; 3] = ["system", "light", "dark"];

/// Held by every read and write, so the file is never renamed or half-written under a reader.
static LOCK: Mutex<()> = Mutex::new(());

/// Makes each temporary file name unique within the process.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Settings {
    /// Where the harness config is. `LABMATE_CONFIG` wins over this when it is set.
    #[ts(type = "string | null")]
    pub config_dir: Option<PathBuf>,
    /// The folder a new chat works in, when the view offers one.
    #[ts(type = "string | null")]
    pub workspace: Option<PathBuf>,
    pub model: Option<String>,
    #[ts(type = "number | null")]
    pub turn_budget: Option<u32>,
    /// `read-only`, `workspace-write` or `full-access`. Anything else is ignored.
    pub mode: Option<String>,
    /// `system`, `light` or `dark`.
    pub theme: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            config_dir: None,
            workspace: None,
            model: None,
            turn_budget: None,
            mode: None,
            theme: "system".into(),
        }
    }
}

/// The settings file in `app_config_dir`.
pub fn file_in(app_config_dir: &Path) -> PathBuf {
    app_config_dir.join(FILE)
}

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The settings at `path`. A missing file gives the defaults. A file that is not UTF-8 or not a
/// JSON object is moved to `settings.json.bad` and the defaults are used. Each field that is of
/// the wrong type is defaulted alone.
pub fn read(path: &Path) -> Settings {
    let _guard = lock();
    read_unlocked(path)
}

fn read_unlocked(path: &Path) -> Settings {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Settings::default(),
        Err(e) => {
            eprintln!("settings: cannot read {}: {e}", path.display());
            return Settings::default();
        }
    };
    let value = String::from_utf8(bytes)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object);
    match value {
        Some(value) => from_value(&value),
        None => {
            keep_aside(path);
            Settings::default()
        }
    }
}

fn keep_aside(path: &Path) {
    eprintln!(
        "settings: {} is not settings; keeping it aside",
        path.display()
    );
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    if let Err(e) = fs::rename(path, &bad) {
        eprintln!("settings: could not rename the bad file: {e}");
    }
}

/// The settings in a JSON object, each field read on its own.
fn from_value(value: &Value) -> Settings {
    let Some(obj) = value.as_object() else {
        return Settings::default();
    };
    let text = |key: &str| {
        obj.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let theme = text("theme")
        .filter(|t| THEMES.contains(&t.as_str()))
        .unwrap_or_else(|| "system".into());
    Settings {
        config_dir: text("config_dir").map(PathBuf::from),
        workspace: text("workspace").map(PathBuf::from),
        model: text("model"),
        turn_budget: obj
            .get("turn_budget")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
        mode: text("mode"),
        theme,
    }
}

/// Writes `s` and returns what the file now says, both under the lock. The temporary file has a
/// name of its own, and any field the file has that `Settings` does not know is kept.
pub fn save(path: &Path, s: &Settings) -> Result<Settings, String> {
    let _guard = lock();
    write_unlocked(path, s)?;
    Ok(read_unlocked(path))
}

fn write_unlocked(path: &Path, s: &Settings) -> Result<(), String> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let fail = |e: io::Error| save_error(dir, &e);
    fs::create_dir_all(dir).map_err(fail)?;
    let mut obj: Map<String, Value> = match fs::read(path) {
        // A broken file is kept as `.bad` rather than written over, as at start-up.
        Ok(bytes) => match serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v.as_object().cloned())
        {
            Some(obj) => obj,
            None => {
                keep_aside(path);
                Map::new()
            }
        },
        Err(_) => Map::new(),
    };
    let opt_text = |v: &Option<String>| v.clone().map_or(Value::Null, Value::from);
    obj.insert(
        "config_dir".into(),
        s.config_dir
            .as_ref()
            .map_or(Value::Null, |p| Value::from(p.display().to_string())),
    );
    obj.insert(
        "workspace".into(),
        s.workspace
            .as_ref()
            .map_or(Value::Null, |p| Value::from(p.display().to_string())),
    );
    obj.insert("model".into(), opt_text(&s.model));
    obj.insert(
        "turn_budget".into(),
        s.turn_budget.map_or(Value::Null, Value::from),
    );
    obj.insert("mode".into(), opt_text(&s.mode));
    obj.insert("theme".into(), Value::from(s.theme.clone()));
    let text = serde_json::to_string_pretty(&Value::Object(obj)).map_err(|e| {
        eprintln!("settings: cannot encode: {e}");
        "Labmate couldn't save its settings.".to_string()
    })?;

    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.{n}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    write_temp_with(&tmp, |f| f.write_all(format!("{text}\n").as_bytes())).map_err(fail)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        save_error(dir, &e)
    })
}

/// Creates `tmp` and fills it with `body`. A file left half-written by a failed write is removed.
fn write_temp_with(
    tmp: &Path,
    body: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let result = fs::File::create(tmp).and_then(|mut file| body(&mut file));
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// The sentence for a failed save: which folder, and what kind of failure.
fn save_error(dir: &Path, e: &io::Error) -> String {
    eprintln!("settings: cannot write in {}: {e}", dir.display());
    let why = match e.kind() {
        io::ErrorKind::PermissionDenied => "the folder isn't writable",
        io::ErrorKind::StorageFull => "the disk is full",
        _ => "the write failed",
    };
    format!(
        "Labmate couldn't save its settings in {}: {why}.",
        dir.display()
    )
}

/// The harness config folder for these settings: `LABMATE_CONFIG` (`env`) wins over the
/// setting, then the default folder.
pub fn config_folder_with(env: Option<std::ffi::OsString>, s: &Settings) -> PathBuf {
    let env = env.filter(|v| !v.is_empty()).map(PathBuf::from);
    let setting = s.config_dir.clone().filter(|p| !p.as_os_str().is_empty());
    config_dir(env.or(setting))
}

/// The harness config folder for these settings, read from the process environment.
pub fn config_folder(s: &Settings) -> PathBuf {
    config_folder_with(std::env::var_os("LABMATE_CONFIG"), s)
}

#[cfg(test)]
mod write_tests {
    use super::*;

    #[test]
    fn a_temporary_file_is_removed_when_its_write_fails() {
        let dir = tempfile::tempdir().unwrap();
        let tmp = dir.path().join("settings.json.1.2.tmp");
        let result = write_temp_with(&tmp, |f| {
            f.write_all(b"partial")?;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert!(result.is_err());
        assert!(
            !tmp.exists(),
            "a failed write must not leave {}",
            tmp.display()
        );
    }
}
