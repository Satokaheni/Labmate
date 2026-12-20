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
    let macos = cfg!(target_os = "macos");
    let is_dev = tauri::is_dev();
    let dev = config.build.dev_url.clone();
    WebviewWindowBuilder::from_config(app, window)?
        .on_navigation(move |url| allowed_address(url, macos, is_dev, dev.as_ref()))
        .build()?;
    Ok(())
}

/// Whether `url` is one of the app's own pages. Refused: anything else (another site, a file, a
/// `javascript:` or `about:` URL).
///
/// - The bundled app, `tauri://localhost`, is always its own page.
/// - `http(s)://tauri.localhost` is the bundled app on Windows and Android, so it is allowed
///   only off macOS, where the page is `tauri://localhost`. (Linux uses `tauri://localhost`,
///   so the rule adds nothing there and does no harm.)
/// - The dev server is allowed only in a dev build (`is_dev`), and only when its address is
///   given. `open_main` passes the address in every build, so `is_dev` is what refuses it in a
///   release build.
pub fn allowed_address(url: &Url, macos: bool, is_dev: bool, dev: Option<&Url>) -> bool {
    if url.scheme() == "tauri" && url.host_str() == Some("localhost") {
        return true;
    }
    if matches!(url.scheme(), "http" | "https") && url.host_str() == Some("tauri.localhost") {
        return !macos;
    }
    match dev {
        Some(dev) if is_dev => {
            url.scheme() == dev.scheme()
                && url.host_str() == dev.host_str()
                && url.port_or_known_default() == dev.port_or_known_default()
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    /// Every combination of platform, dev or release, and whether a dev address is passed.
    fn combinations() -> Vec<(bool, bool, Option<Url>)> {
        let mut out = Vec::new();
        for macos in [true, false] {
            for is_dev in [true, false] {
                for dev in [None, Some(u("http://localhost:1420"))] {
                    out.push((macos, is_dev, dev));
                }
            }
        }
        out
    }

    #[test]
    fn the_bundled_app_is_allowed_everywhere() {
        for (macos, is_dev, dev) in combinations() {
            let ok = |raw: &str| allowed_address(&u(raw), macos, is_dev, dev.as_ref());
            assert!(
                ok("tauri://localhost/index.html"),
                "{macos} {is_dev} {dev:?}"
            );
        }
    }

    #[test]
    fn the_windows_and_linux_bundled_address_is_allowed_only_off_macos() {
        for (macos, is_dev, dev) in combinations() {
            let ok = |raw: &str| allowed_address(&u(raw), macos, is_dev, dev.as_ref());
            assert_eq!(
                ok("http://tauri.localhost/"),
                !macos,
                "{macos} {is_dev} {dev:?}"
            );
            assert_eq!(
                ok("https://tauri.localhost/"),
                !macos,
                "{macos} {is_dev} {dev:?}"
            );
        }
    }

    #[test]
    fn the_dev_server_is_allowed_only_in_a_dev_build() {
        for (macos, is_dev, dev) in combinations() {
            let ok = |raw: &str| allowed_address(&u(raw), macos, is_dev, dev.as_ref());
            let expected = is_dev && dev.is_some();
            assert_eq!(
                ok("http://localhost:1420/src/main.tsx"),
                expected,
                "{macos} {is_dev} {dev:?}"
            );
            assert!(!ok("http://localhost:9999/"), "{macos} {is_dev} {dev:?}");
        }
    }

    #[test]
    fn a_release_build_refuses_the_dev_server_even_if_its_address_is_passed() {
        for macos in [true, false] {
            let dev = u("http://localhost:1420");
            assert!(!allowed_address(
                &u("http://localhost:1420/"),
                macos,
                false,
                Some(&dev)
            ));
        }
    }

    #[test]
    fn other_sites_files_and_scripts_are_refused_everywhere() {
        for (macos, is_dev, dev) in combinations() {
            let ok = |raw: &str| allowed_address(&u(raw), macos, is_dev, dev.as_ref());
            for raw in [
                "https://example.org/",
                "https://tauri.localhost.example.org/",
                "file:///Users/someone/secret.txt",
                "javascript:alert(1)",
                "about:blank",
                "data:text/html,hi",
            ] {
                assert!(
                    !ok(raw),
                    "{raw} should be refused: {macos} {is_dev} {dev:?}"
                );
            }
        }
    }
}
