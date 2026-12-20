//! Quitting. Every way out goes through one decision. Closing the window, and ⌘Q from the app's
//! menu, ask first when a run is live, then stop every run and exit. Dock > Quit and logging out
//! send `terminate:`, which cannot be asked about, so the exit blocks on the stop instead, for at
//! most `STOP_LIMIT`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, Window, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

use crate::app_state::Engine;
use crate::sessions::Sessions;

/// How long the runs get to stop once quitting has begun.
pub const STOP_LIMIT: Duration = Duration::from_secs(5);

/// Where quitting has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Nothing has been asked of the runs yet.
    Running,
    /// `stop_all` is running; the window and the exit wait for it.
    Stopping,
    /// `stop_all` has returned; the app may close.
    Stopped,
}

/// What a close or quit request does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Let the close or exit go ahead.
    Allow,
    /// Keep the app up and show the question.
    Ask,
    /// Keep the app up and stop every run, then exit.
    Stop,
    /// Keep the app up and do nothing new: the question is up, or the stop is running.
    Wait,
}

/// The one decision for a close or quit request.
pub fn decide(stage: Stage, asking: bool, runs_live: bool) -> Action {
    match stage {
        Stage::Stopped => Action::Allow,
        Stage::Stopping => Action::Wait,
        Stage::Running if asking => Action::Wait,
        Stage::Running if runs_live => Action::Ask,
        Stage::Running => Action::Stop,
    }
}

pub struct Quit {
    stage: Mutex<Stage>,
    /// The question is on screen.
    asking: AtomicBool,
    /// Set once `stop_all` has returned, so a blocked exit can stop waiting.
    done: (Mutex<bool>, Condvar),
}

impl Default for Quit {
    fn default() -> Quit {
        Quit {
            stage: Mutex::new(Stage::Running),
            asking: AtomicBool::new(false),
            done: (Mutex::new(false), Condvar::new()),
        }
    }
}

impl Quit {
    fn stage(&self) -> Stage {
        *lock(&self.stage)
    }

    fn set_stage(&self, stage: Stage) {
        *lock(&self.stage) = stage;
    }

    fn mark_done(&self) {
        let (flag, cv) = &self.done;
        *lock(flag) = true;
        cv.notify_all();
    }

    /// Waits for `stop_all` to return, for at most `limit`.
    fn wait_done(&self, limit: Duration) {
        let (flag, cv) = &self.done;
        let guard = lock(flag);
        let _ = cv.wait_timeout_while(guard, limit, |done| !*done);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The sessions, when the store was opened. Without them there is nothing to stop.
fn opened(app: &AppHandle) -> Option<Sessions> {
    app.state::<Engine>().opened()
}

/// A close or quit request from the window or the menu. Returns true when it may go ahead.
fn request(app: &AppHandle) -> bool {
    let Some(sessions) = opened(app) else {
        return true;
    };
    let quit = app.state::<Quit>();
    let runs_live = !sessions.running().is_empty();
    match decide(quit.stage(), quit.asking.load(Ordering::SeqCst), runs_live) {
        Action::Allow => true,
        Action::Wait => false,
        Action::Ask => {
            ask(app, sessions);
            false
        }
        Action::Stop => {
            begin_stop(app, sessions, true);
            false
        }
    }
}

/// The main window's close button.
pub fn on_window_event(window: &Window, event: &WindowEvent) {
    let WindowEvent::CloseRequested { api, .. } = event else {
        return;
    };
    if window.label() == "main" && !request(window.app_handle()) {
        api.prevent_close();
    }
}

/// ⌘Q from the app's menu.
pub fn quit_from_menu(app: &AppHandle) {
    if request(app) {
        app.exit(0);
    }
}

/// ⌘Q (when nothing asked the exit), and the last window closing.
pub fn on_run_event(app: &AppHandle, event: &RunEvent) {
    match event {
        RunEvent::ExitRequested { code, api, .. } => {
            // An exit the app asked for (it has a code) was already dealt with.
            if code.is_none() && !request(app) {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => on_exit(app),
        _ => {}
    }
}

/// The exit that `terminate:` (Dock > Quit, logging out) causes. It cannot be prevented or
/// asked about, so the stop runs here and the exit waits for it, for at most `STOP_LIMIT`.
fn on_exit(app: &AppHandle) {
    let Some(sessions) = opened(app) else {
        return;
    };
    let quit = app.state::<Quit>();
    if quit.stage() == Stage::Stopped {
        return;
    }
    begin_stop(app, sessions, false);
    app.state::<Quit>().wait_done(STOP_LIMIT);
}

/// What a signal does here: the same stop as quitting, then the exit.
struct OnSignal(AppHandle);

impl crate::signals::Stopper for OnSignal {
    fn stop_then_exit(&self) {
        match opened(&self.0) {
            Some(sessions) => begin_stop(&self.0, sessions, true),
            None => self.0.exit(0),
        }
    }

    fn exit_now(&self) {
        std::process::exit(1);
    }
}

/// Starts listening for SIGTERM, SIGINT and SIGHUP. Called from the setup hook.
pub fn stop_on_signals(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        match crate::signals::listen() {
            Ok(rx) => crate::signals::react(rx, std::sync::Arc::new(OnSignal(app))).await,
            Err(e) => eprintln!("could not listen for signals: {e}"),
        }
    });
}

fn ask(app: &AppHandle, sessions: Sessions) {
    let quit = app.state::<Quit>();
    quit.asking.store(true, Ordering::SeqCst);
    let handle = app.clone();
    app.dialog()
        .message("A run is going. Stop it and quit?")
        .title("Labmate")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "Stop and quit".into(),
            "Keep running".into(),
        ))
        .show(move |stop| {
            settle(&handle.state::<Quit>(), stop, || {
                begin_stop(&handle, sessions, true)
            });
        });
}

/// Moves from running to stopping, then stops every run on the async runtime. Once they have
/// stopped, marks the stop done and, if `then_exit`, exits the app.
fn begin_stop(app: &AppHandle, sessions: Sessions, then_exit: bool) {
    let quit = app.state::<Quit>();
    if quit.stage() != Stage::Running {
        return;
    }
    quit.set_stage(Stage::Stopping);
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        sessions.stop_all(STOP_LIMIT).await;
        let quit = handle.state::<Quit>();
        quit.set_stage(Stage::Stopped);
        quit.mark_done();
        if then_exit {
            handle.exit(0);
        }
    });
}

/// Records the answer to the question. "Stop and quit" starts the stop first, and only then is the
/// question cleared, so a close in between waits rather than asking again.
fn settle(quit: &Quit, stop: bool, stop_action: impl FnOnce()) {
    if stop {
        stop_action();
    }
    quit.asking.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_close_button_asks_when_a_run_is_live() {
        assert_eq!(decide(Stage::Running, false, true), Action::Ask);
    }

    #[test]
    fn the_close_button_stops_and_exits_when_nothing_runs() {
        assert_eq!(decide(Stage::Running, false, false), Action::Stop);
    }

    #[test]
    fn a_second_close_or_quit_during_the_question_does_not_ask_again() {
        assert_eq!(decide(Stage::Running, true, true), Action::Wait);
        assert_eq!(decide(Stage::Running, true, false), Action::Wait);
    }

    #[test]
    fn a_close_or_quit_during_the_stop_is_prevented_and_starts_nothing() {
        assert_eq!(decide(Stage::Stopping, false, true), Action::Wait);
        assert_eq!(decide(Stage::Stopping, false, false), Action::Wait);
    }

    #[test]
    fn after_the_stop_the_close_and_the_exit_are_allowed() {
        assert_eq!(decide(Stage::Stopped, false, false), Action::Allow);
        assert_eq!(decide(Stage::Stopped, false, true), Action::Allow);
    }

    #[test]
    fn keep_running_clears_the_question_and_starts_no_stop() {
        let quit = Quit::default();
        quit.asking.store(true, Ordering::SeqCst);
        let mut stopped = false;
        settle(&quit, false, || stopped = true);
        assert!(!stopped);
        assert!(!quit.asking.load(Ordering::SeqCst));
        assert_eq!(quit.stage(), Stage::Running);
        // The next close or quit asks again.
        assert_eq!(
            decide(quit.stage(), quit.asking.load(Ordering::SeqCst), true),
            Action::Ask
        );
    }

    #[test]
    fn stop_and_quit_starts_the_stop_while_the_question_is_still_open() {
        let quit = Quit::default();
        quit.asking.store(true, Ordering::SeqCst);
        let mut asking_during_stop = None;
        settle(&quit, true, || {
            asking_during_stop = Some(quit.asking.load(Ordering::SeqCst));
            quit.set_stage(Stage::Stopping);
        });
        assert_eq!(
            asking_during_stop,
            Some(true),
            "the stop runs before the question clears"
        );
        assert!(!quit.asking.load(Ordering::SeqCst));
        assert_eq!(
            decide(quit.stage(), quit.asking.load(Ordering::SeqCst), true),
            Action::Wait
        );
    }

    #[test]
    fn a_wait_for_the_stop_gives_up_at_the_limit() {
        let q = Quit::default();
        let started = std::time::Instant::now();
        q.wait_done(Duration::from_millis(200));
        assert!(started.elapsed() >= Duration::from_millis(190));
        q.mark_done();
        let again = std::time::Instant::now();
        q.wait_done(Duration::from_secs(5));
        assert!(
            again.elapsed() < Duration::from_millis(100),
            "a done stop does not wait"
        );
    }
}
