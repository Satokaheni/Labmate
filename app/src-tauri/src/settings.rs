//! The app's settings: `settings.json` in the app's config folder. Every read and write holds one
//! lock, so two saves at once cannot share a temporary file, and a read cannot move a file a
//! save is writing. A save writes a unique temporary file and renames it over the old one, and
//! keeps any field a newer version wrote. A file that is not UTF-8 or not a JSON object is moved
//! to `settings.json.bad`; a field of the wrong type is defaulted on its own.

use std::fs;
use std::io;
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
    let mut obj: Map<String, Value> = fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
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
    fs::write(&tmp, format!("{text}\n")).map_err(fail)?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        save_error(dir, &e)
    })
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
mod tests {
    use super::*;
    use std::ffi::OsString;

    fn temp_file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        (dir, path)
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let (_dir, path) = temp_file();
        assert_eq!(read(&path), Settings::default());
    }

    #[test]
    fn what_is_saved_is_read_back() {
        let (_dir, path) = temp_file();
        let s = Settings {
            config_dir: Some(PathBuf::from("/cfg")),
            workspace: Some(PathBuf::from("/work")),
            model: Some("qwen38-27b".into()),
            turn_budget: Some(4096),
            mode: Some("read-only".into()),
            theme: "dark".into(),
        };
        assert_eq!(save(&path, &s).unwrap(), s);
        assert_eq!(read(&path), s);
    }

    #[test]
    fn two_saves_at_once_both_succeed_and_nothing_is_lost() {
        let (dir, path) = temp_file();
        let rounds = 300;
        let handles: Vec<_> = ["light", "dark"]
            .into_iter()
            .map(|theme| {
                let path = path.clone();
                std::thread::spawn(move || {
                    for i in 0..rounds {
                        let s = Settings {
                            model: Some(format!("{theme}-{i}")),
                            theme: theme.to_string(),
                            ..Settings::default()
                        };
                        let back = save(&path, &s).expect("a save never fails under contention");
                        assert_eq!(back, s, "the read-back is what was written");
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        assert!(
            !dir.path().join("settings.json.bad").exists(),
            "no file was moved aside"
        );
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");
    }

    #[test]
    fn a_file_that_is_not_utf8_is_kept_aside() {
        let (dir, path) = temp_file();
        fs::write(&path, [0xff, 0xfe, 0x00, b'{']).unwrap();
        assert_eq!(read(&path), Settings::default());
        assert!(!path.exists());
        assert!(dir.path().join("settings.json.bad").exists());
    }

    #[test]
    fn a_file_that_is_not_an_object_is_kept_aside() {
        let (dir, path) = temp_file();
        fs::write(&path, "[1, 2]").unwrap();
        assert_eq!(read(&path), Settings::default());
        assert!(dir.path().join("settings.json.bad").exists());
    }

    #[test]
    fn a_field_of_the_wrong_type_defaults_alone() {
        let (_dir, path) = temp_file();
        fs::write(
            &path,
            r#"{"theme":null,"config_dir":"/my/config","model":"m","turn_budget":"lots"}"#,
        )
        .unwrap();
        let s = read(&path);
        assert_eq!(s.theme, "system", "the bad theme defaults");
        assert_eq!(
            s.config_dir,
            Some(PathBuf::from("/my/config")),
            "the other fields survive"
        );
        assert_eq!(s.model.as_deref(), Some("m"));
        assert_eq!(s.turn_budget, None);
    }

    #[test]
    fn a_field_from_a_newer_version_survives_a_save() {
        let (_dir, path) = temp_file();
        fs::write(&path, r#"{"theme":"light","future_field":[1,2]}"#).unwrap();
        let mut s = read(&path);
        s.model = Some("qwen38-27b".into());
        save(&path, &s).unwrap();
        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["future_field"], serde_json::json!([1, 2]));
        assert_eq!(raw["model"], "qwen38-27b");
    }

    #[test]
    fn an_unknown_theme_is_read_as_system() {
        let (_dir, path) = temp_file();
        fs::write(&path, r#"{"theme":"neon"}"#).unwrap();
        assert_eq!(read(&path).theme, "system");
    }

    #[test]
    fn an_empty_config_dir_is_unset() {
        let (_dir, path) = temp_file();
        fs::write(&path, r#"{"config_dir":""}"#).unwrap();
        assert_eq!(read(&path).config_dir, None);
    }

    #[test]
    fn a_save_that_cannot_write_says_which_folder() {
        let dir = tempfile::tempdir().unwrap();
        let blocker = dir.path().join("blocker");
        fs::write(&blocker, "x").unwrap();
        let path = blocker.join(FILE);
        let err = save(&path, &Settings::default()).unwrap_err();
        assert!(err.contains(&blocker.display().to_string()), "{err}");
    }

    #[test]
    fn the_config_folder_takes_the_environment_then_the_setting_then_the_default() {
        let with_setting = Settings {
            config_dir: Some(PathBuf::from("/from/setting")),
            ..Settings::default()
        };
        assert_eq!(
            config_folder_with(Some(OsString::from("/from/env")), &with_setting),
            PathBuf::from("/from/env")
        );
        assert_eq!(
            config_folder_with(None, &with_setting),
            PathBuf::from("/from/setting")
        );
        assert_eq!(
            config_folder_with(Some(OsString::new()), &with_setting),
            PathBuf::from("/from/setting"),
            "an empty environment value is unset"
        );
    }
}
