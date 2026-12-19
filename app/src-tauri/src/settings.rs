//! The app's settings: `settings.json` in the app's config folder. Written to a temporary file and
//! renamed, so a crash never leaves half a file. A file that won't parse is kept as
//! `settings.json.bad` and the defaults are used.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use lm_core::setup::config_dir;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const FILE: &str = "settings.json";

/// The theme names the view may save.
pub const THEMES: [&str; 3] = ["system", "light", "dark"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(default)]
pub struct Settings {
    /// Where the harness config is. Overridden by `LABMATE_CONFIG` when that is set.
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

/// The settings at `path`. A missing file gives the defaults. A file that won't parse is renamed
/// to `settings.json.bad` and the defaults are used.
pub fn read(path: &Path) -> Settings {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Settings::default(),
        Err(e) => {
            eprintln!("settings: cannot read {}: {e}", path.display());
            return Settings::default();
        }
    };
    match serde_json::from_str::<Settings>(&text) {
        Ok(mut s) => {
            if !THEMES.contains(&s.theme.as_str()) {
                s.theme = "system".into();
            }
            s
        }
        Err(e) => {
            eprintln!(
                "settings: {} does not parse ({e}); keeping it aside",
                path.display()
            );
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            if let Err(e) = fs::rename(path, &bad) {
                eprintln!("settings: could not rename the bad file: {e}");
            }
            Settings::default()
        }
    }
}

/// Writes `s` to `path` through a temporary file in the same folder, then renames it over.
pub fn write(path: &Path, s: &Settings) -> Result<(), String> {
    let fail = |e: io::Error| {
        eprintln!("settings: cannot write {}: {e}", path.display());
        "Labmate couldn't save its settings.".to_string()
    };
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(fail)?;
    let text = serde_json::to_string_pretty(s).map_err(|e| {
        eprintln!("settings: cannot encode: {e}");
        "Labmate couldn't save its settings.".to_string()
    })?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, format!("{text}\n")).map_err(fail)?;
    fs::rename(&tmp, path).map_err(fail)
}

/// The harness config folder for these settings. `LABMATE_CONFIG` wins over the setting, then
/// the default folder.
pub fn config_folder(s: &Settings) -> PathBuf {
    let env = std::env::var_os("LABMATE_CONFIG")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    config_dir(env.or_else(|| s.config_dir.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        (dir, path)
    }

    #[test]
    fn a_missing_file_gives_the_defaults() {
        let (_dir, path) = temp_file();
        assert_eq!(read(&path), Settings::default());
        assert_eq!(read(&path).theme, "system");
    }

    #[test]
    fn what_is_written_is_read_back() {
        let (_dir, path) = temp_file();
        let s = Settings {
            config_dir: Some(PathBuf::from("/cfg")),
            workspace: Some(PathBuf::from("/work")),
            model: Some("qwen38-27b".into()),
            turn_budget: Some(4096),
            mode: Some("read-only".into()),
            theme: "dark".into(),
        };
        write(&path, &s).unwrap();
        assert_eq!(read(&path), s);
        assert!(
            !path.with_file_name("settings.json.tmp").exists(),
            "temp file is renamed away"
        );
    }

    #[test]
    fn unknown_fields_are_ignored_and_missing_ones_default() {
        let (_dir, path) = temp_file();
        fs::write(
            &path,
            r#"{"theme":"light","future_field":[1,2],"model":"m"}"#,
        )
        .unwrap();
        let s = read(&path);
        assert_eq!(s.theme, "light");
        assert_eq!(s.model.as_deref(), Some("m"));
        assert_eq!(s.mode, None);
    }

    #[test]
    fn a_corrupt_file_is_kept_aside_and_the_defaults_are_used() {
        let (dir, path) = temp_file();
        fs::write(&path, "{ this is not json").unwrap();
        assert_eq!(read(&path), Settings::default());
        assert!(!path.exists(), "the corrupt file is moved");
        let bad = dir.path().join("settings.json.bad");
        assert_eq!(fs::read_to_string(bad).unwrap(), "{ this is not json");
    }

    #[test]
    fn an_unknown_theme_is_read_as_system() {
        let (_dir, path) = temp_file();
        fs::write(&path, r#"{"theme":"neon"}"#).unwrap();
        assert_eq!(read(&path).theme, "system");
    }
}
