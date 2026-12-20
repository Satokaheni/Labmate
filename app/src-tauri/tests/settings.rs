//! Tests for `settings`, kept out of the source file to hold its line limit.

use labmate_app::settings::*;
use serde_json::Value;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;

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

#[test]
fn a_broken_file_is_kept_aside_before_a_save_writes_over_it() {
    let (_dir, path) = temp_file();
    fs::write(&path, "{ not json").unwrap();
    save(&path, &Settings::default()).unwrap();
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    assert_eq!(
        fs::read_to_string(PathBuf::from(bad)).unwrap(),
        "{ not json"
    );
}
