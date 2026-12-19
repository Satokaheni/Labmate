//! Opening a link in the browser and showing a chat's folder in Finder. The webview has no
//! opener permission: these are the only ways out, and each checks what it is given first.

use std::path::{Path, PathBuf};

use url::{Host, Url};

use crate::error::AppError;
use crate::sessions::Sessions;

/// A link the app may open: `http` or `https`, with a host, and no user name or password in it.
pub fn checked_link(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw.trim()).map_err(|_| "That isn't a web address.".to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("Only web addresses (http and https) can be opened.".into());
    }
    if url.host().is_none() {
        return Err("That web address has no host.".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("Addresses with a user name or password can't be opened.".into());
    }
    Ok(url)
}

/// Opens a checked link in the default browser.
pub fn open_link(raw: &str) -> Result<(), String> {
    let url = checked_link(raw)?;
    tauri_plugin_opener::open_url(url.as_str(), None::<&str>)
        .map_err(|_| "Labmate couldn't open that link.".to_string())
}

/// The folder to show for `path`, when it is the folder of a saved chat and still exists.
pub fn reveal_target(sessions: &Sessions, path: &str) -> Result<PathBuf, AppError> {
    let saved = sessions
        .list()?
        .into_iter()
        .any(|chat| Path::new(&chat.workspace) == Path::new(path));
    if !saved {
        return Err(AppError::Setup(
            "That folder isn't the folder of a saved chat.".into(),
        ));
    }
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(AppError::Setup(format!(
            "The folder {path} is gone, so it can't be shown."
        )));
    }
    Ok(dir)
}

/// Shows a chat's folder in Finder.
pub fn reveal_folder(sessions: &Sessions, path: &str) -> Result<(), String> {
    let dir = reveal_target(sessions, path).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(&dir)
        .map_err(|_| "Labmate couldn't show that folder.".to_string())
}

/// Whether `url`'s host is this machine. Only used to word a message.
pub fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name.eq_ignore_ascii_case("localhost"),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::Sessions;

    #[test]
    fn web_addresses_are_allowed() {
        assert!(checked_link("https://example.org/a?b=1").is_ok());
        assert!(checked_link("http://127.0.0.1:18000/v1").is_ok());
    }

    #[test]
    fn every_other_scheme_is_refused() {
        for raw in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:someone@example.org",
            "ftp://example.org/x",
            "labmate://open",
        ] {
            assert!(checked_link(raw).is_err(), "{raw} should be refused");
        }
    }

    #[test]
    fn a_link_with_credentials_or_no_host_is_refused() {
        assert!(checked_link("https://user:secret@example.org/").is_err());
        assert!(checked_link("https://user@example.org/").is_err());
        assert!(checked_link("not a link").is_err());
    }

    #[test]
    fn a_refused_link_says_why_without_echoing_it() {
        let err = checked_link("file:///Users/someone/secret.txt").unwrap_err();
        assert!(!err.contains("secret"));
    }

    fn sessions_with_chat(workspace: &Path) -> (tempfile::TempDir, Sessions) {
        let dir = tempfile::tempdir().unwrap();
        let sessions = Sessions::open(&dir.path().join("events.db")).unwrap();
        sessions
            .shared()
            .store
            .new_conversation("a chat", &workspace.display().to_string(), "m")
            .unwrap();
        (dir, sessions)
    }

    #[test]
    fn a_saved_chats_folder_can_be_revealed() {
        let ws = tempfile::tempdir().unwrap();
        let (_dir, sessions) = sessions_with_chat(ws.path());
        let got = reveal_target(&sessions, &ws.path().display().to_string()).unwrap();
        assert_eq!(got, ws.path());
    }

    #[test]
    fn any_other_folder_is_refused() {
        let ws = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let (_dir, sessions) = sessions_with_chat(ws.path());
        let err = reveal_target(&sessions, &other.path().display().to_string()).unwrap_err();
        assert!(err.to_string().contains("isn't the folder of a saved chat"));
    }

    #[test]
    fn a_saved_folder_that_is_gone_says_so() {
        let ws = tempfile::tempdir().unwrap();
        let path = ws.path().to_path_buf();
        let (_dir, sessions) = sessions_with_chat(&path);
        drop(ws);
        let err = reveal_target(&sessions, &path.display().to_string()).unwrap_err();
        let said = err.to_string();
        assert!(said.contains("is gone"), "{said}");
        assert!(!said.contains("continue"), "{said}");
    }

    #[test]
    fn loopback_hosts_are_recognised() {
        let url = |s: &str| Url::parse(s).unwrap();
        assert!(is_loopback(&url("http://127.0.0.1:18000/v1")));
        assert!(is_loopback(&url("http://[::1]:8000/")));
        assert!(is_loopback(&url("http://localhost:8000/")));
        assert!(!is_loopback(&url("https://api.example.org/v1")));
    }
}
