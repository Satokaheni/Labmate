//! Quitting. Closing the window or ⌘Q always goes through `stop_all` (5 s limit) before the app
//! exits, so a message sent a moment before quitting, still in setup, is stopped too. The
//! question "Stop and quit / Keep running" shows only when a run is live, once at a time. The exit
//! that follows does not ask again.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, Window, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use crate::app_state::Engine;
use crate::sessions::Sessions;

/// How long the runs get to stop once quitting has begun.
pub const STOP_LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub struct Quit {
    /// The question is on screen. A second close or quit while it is up does not ask again.
    asking: AtomicBool,
    /// Quitting has begun: the exit must not ask again.
    quitting: AtomicBool,
}

/// The sessions, when the store was opened. Without them there is nothing to stop.
fn opened(app: &AppHandle) -> Option<Sessions> {
    app.state::<Engine>().opened()
}

fn is_quitting(app: &AppHandle) -> bool {
    app.state::<Quit>().quitting.load(Ordering::SeqCst)
}

/// The main window's close button.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() != "main" {
        return;
    }
    let app = window.app_handle();
    if is_quitting(app) {
        return;
    }
    if let Some(sessions) = opened(app) {
        api.prevent_close();
        quit(app, sessions);
    }
}

/// ⌘Q, and the last window closing.
pub fn on_run_event(app: &AppHandle, event: &RunEvent) {
    let RunEvent::ExitRequested { code, api, .. } = event else {
        return;
    };
    // An exit the app asked for (it has a code) was already dealt with.
    if code.is_some() || is_quitting(app) {
        return;
    }
    if let Some(sessions) = opened(app) {
        api.prevent_exit();
        quit(app, sessions);
    }
}

/// Asks first when a run is live; otherwise stops and exits straight away.
fn quit(app: &AppHandle, sessions: Sessions) {
    if sessions.running().is_empty() {
        stop_then_exit(app, sessions);
        return;
    }
    let quit = app.state::<Quit>();
    if quit.asking.swap(true, Ordering::SeqCst) {
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message("A run is going. Stop it and quit?")
        .title("Labmate")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Stop and quit".into(),
            "Keep running".into(),
        ))
        .show(move |stop| {
            handle.state::<Quit>().asking.store(false, Ordering::SeqCst);
            if stop {
                stop_then_exit(&handle, sessions);
            }
        });
}

/// Marks quitting, stops every run within `STOP_LIMIT`, then exits.
fn stop_then_exit(app: &AppHandle, sessions: Sessions) {
    app.state::<Quit>().quitting.store(true, Ordering::SeqCst);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        sessions.stop_all(STOP_LIMIT).await;
        handle.exit(0);
    });
}
