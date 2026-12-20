//! Ending the app with a signal. SIGTERM, SIGINT and SIGHUP stop every run as quitting does and
//! then exit; a second signal exits at once, as the command line's does. A command the agent runs
//! is in its own process group, so it would outlive an app that just died. SIGKILL can't be
//! caught: nothing here helps with it.

use std::sync::Arc;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

/// What a signal does to the app.
pub trait Stopper: Send + Sync + 'static {
    /// Stops every run, then exits. Returns at once.
    fn stop_then_exit(&self);
    /// Exits now, without waiting for anything.
    fn exit_now(&self);
}

/// Signals this soon after the first are part of the same event: a closing terminal can send
/// SIGHUP twice within a millisecond.
const SAME_EVENT: std::time::Duration = std::time::Duration::from_secs(1);

/// Reacts to the signals that arrive on `signals`: the first begins the stop, and one that comes
/// later than `SAME_EVENT` after it exits at once.
pub async fn react(mut signals: UnboundedReceiver<()>, stopper: Arc<dyn Stopper>) {
    if signals.recv().await.is_none() {
        return;
    }
    let first = tokio::time::Instant::now();
    stopper.stop_then_exit();
    while signals.recv().await.is_some() {
        if first.elapsed() >= SAME_EVENT {
            stopper.exit_now();
            return;
        }
    }
}

/// A channel that gets one message for each SIGTERM, SIGINT or SIGHUP. Must be called inside a
/// Tokio runtime. On other systems nothing is ever sent.
#[cfg(unix)]
pub fn listen() -> std::io::Result<UnboundedReceiver<()>> {
    use tokio::signal::unix::{SignalKind, signal};
    let (tx, rx) = unbounded_channel();
    for kind in [
        SignalKind::terminate(),
        SignalKind::interrupt(),
        SignalKind::hangup(),
    ] {
        let mut stream = signal(kind)?;
        let tx = tx.clone();
        tokio::spawn(async move {
            while stream.recv().await.is_some() {
                if tx.send(()).is_err() {
                    break;
                }
            }
        });
    }
    Ok(rx)
}

#[cfg(not(unix))]
pub fn listen() -> std::io::Result<UnboundedReceiver<()>> {
    Ok(unbounded_channel().1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Fake {
        stops: AtomicUsize,
        exits: AtomicUsize,
    }

    impl Stopper for Fake {
        fn stop_then_exit(&self) {
            self.stops.fetch_add(1, Ordering::SeqCst);
        }
        fn exit_now(&self) {
            self.exits.fetch_add(1, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn the_first_signal_stops_and_the_second_exits_at_once() {
        let fake = Arc::new(Fake::default());
        let (tx, rx) = unbounded_channel();
        let task = tokio::spawn(react(rx, fake.clone()));
        tx.send(()).unwrap();
        // A second signal a moment later is another request, not part of the first event.
        tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
        assert_eq!(fake.stops.load(Ordering::SeqCst), 1);
        assert_eq!(
            fake.exits.load(Ordering::SeqCst),
            0,
            "one signal doesn't exit"
        );
        tx.send(()).unwrap();
        task.await.unwrap();
        assert_eq!(fake.stops.load(Ordering::SeqCst), 1);
        assert_eq!(fake.exits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn two_signals_at_once_are_one_request() {
        // A closing terminal can send SIGHUP twice within a millisecond.
        let fake = Arc::new(Fake::default());
        let (tx, rx) = unbounded_channel();
        let task = tokio::spawn(react(rx, fake.clone()));
        tx.send(()).unwrap();
        tx.send(()).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(fake.stops.load(Ordering::SeqCst), 1);
        assert_eq!(
            fake.exits.load(Ordering::SeqCst),
            0,
            "the stop is not cut short"
        );
        assert!(!task.is_finished());
        drop(tx);
        task.await.unwrap();
    }

    #[tokio::test]
    async fn no_signal_does_nothing() {
        let fake = Arc::new(Fake::default());
        let (tx, rx) = unbounded_channel();
        let task = tokio::spawn(react(rx, fake.clone()));
        drop(tx);
        task.await.unwrap();
        assert_eq!(fake.stops.load(Ordering::SeqCst), 0);
        assert_eq!(fake.exits.load(Ordering::SeqCst), 0);
    }
}
