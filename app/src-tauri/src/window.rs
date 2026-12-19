//! The main window. It is built here, not from `tauri.conf.json`, so it can refuse navigation
//! away from the app's own pages. The settings stay in the config file, which marks the window
//! `create: false` so Tauri does not build it a second time.

use tauri::{AppHandle, Url, WebviewWindowBuilder};

/// Opens the main window with the settings from the config file.
pub fn open_main(app: &AppHandle) -> tauri::Result<()> {
    let config = app.config();
    let window = config
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .ok_or(tauri::Error::WindowNotFound)?;
    let dev = config.build.dev_url.clone();
    WebviewWindowBuilder::from_config(app, window)?
        .on_navigation(move |url| is_own_address(url, dev.as_ref()))
        .build()?;
    Ok(())
}

/// Whether `url` is one of the app's own pages: the bundled app, or the dev server when `dev`
/// is given. Anything else (another site, a file, a `javascript:` URL) is refused.
pub fn is_own_address(url: &Url, dev: Option<&Url>) -> bool {
    let bundled = matches!(url.scheme(), "tauri") && url.host_str() == Some("localhost")
        || matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost");
    if bundled {
        return true;
    }
    match dev {
        Some(dev) => {
            url.scheme() == dev.scheme()
                && url.host_str() == dev.host_str()
                && url.port_or_known_default() == dev.port_or_known_default()
        }
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn the_bundled_app_is_allowed() {
        assert!(is_own_address(&u("tauri://localhost/index.html"), None));
        assert!(is_own_address(&u("http://tauri.localhost/"), None));
    }

    #[test]
    fn other_sites_files_and_scripts_are_refused() {
        for raw in [
            "https://example.org/",
            "https://tauri.localhost.example.org/",
            "file:///Users/someone/secret.txt",
            "javascript:alert(1)",
            "http://localhost:1420/",
        ] {
            assert!(!is_own_address(&u(raw), None), "{raw} should be refused");
        }
    }

    #[test]
    fn in_dev_the_dev_server_is_allowed_and_nothing_else() {
        let dev = u("http://localhost:1420");
        assert!(is_own_address(
            &u("http://localhost:1420/src/main.tsx"),
            Some(&dev)
        ));
        assert!(!is_own_address(&u("http://localhost:9999/"), Some(&dev)));
        assert!(!is_own_address(&u("https://localhost:1420/"), Some(&dev)));
        assert!(!is_own_address(&u("http://example.org/"), Some(&dev)));
    }
}
