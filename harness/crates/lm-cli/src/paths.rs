//! Where the config dir and the event store live when no flag says.

use std::path::PathBuf;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `--config`, else `$LABMATE_CONFIG`, else `~/.labmate/config`.
pub fn config_dir(flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| env_path("LABMATE_CONFIG"))
        .unwrap_or_else(|| home().join(".labmate").join("config"))
}

/// `--store`, else `$LABMATE_STORE`, else `~/.labmate/store/events.db`.
pub fn store_path(flag: Option<PathBuf>) -> PathBuf {
    flag.or_else(|| env_path("LABMATE_STORE"))
        .unwrap_or_else(|| home().join(".labmate").join("store").join("events.db"))
}
