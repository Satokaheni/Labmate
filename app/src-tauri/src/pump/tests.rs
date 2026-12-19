//! The pump's catch-up, driven by events sent straight into its channel while the store's tables
//! are renamed away and back. Real time: a retry comes after a quiet second.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use lm_core::events::{RunEvent, StoredEvent};
use lm_store::{ConversationId, EventKind, SessionId, Store};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{PumpSpec, Sink, spawn};
use crate::approvals::Approvals;
use crate::run::{Registry, Run};
use crate::ui_event::{UiEnvelope, UiEvent};

/// What the view got, as short words: `asked c1`, `answered c1`, `incomplete`, `run_closed`.
#[derive(Default)]
struct Seen(Mutex<Vec<String>>);

impl Sink for Seen {
    fn send(&self, batch: Vec<UiEnvelope>) -> bool {
        let mut seen = self.0.lock().unwrap();
        for e in batch {
            seen.push(match &e.event {
                UiEvent::ApprovalAsked { call_id, .. } => format!("asked {call_id}"),
                UiEvent::ApprovalAnswered { call_id, .. } => format!("answered {call_id}"),
                UiEvent::Incomplete => "incomplete".into(),
                UiEvent::RunClosed { .. } => "run_closed".into(),
                other => serde_json::to_value(other).unwrap()["type"]
                    .as_str()
                    .unwrap()
                    .to_string(),
            });
        }
        true
    }
}

impl Seen {
    fn all(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }

    async fn until(&self, what: &str) {
        for _ in 0..1200 {
            if self.all().iter().any(|s| s == what) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the view never got {what:?}: {:?}", self.all());
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    store: Arc<Store>,
    db: rusqlite::Connection,
    conversation: ConversationId,
    session: Option<SessionId>,
    tx: broadcast::Sender<RunEvent>,
    seen: Arc<Seen>,
}

impl Rig {
    /// `with_session`: the turn's session row exists. The harness goes on without one when it
    /// can't write it, and then no event of the turn has a seq.
    fn new(with_session: bool) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("events.db");
        let store = Arc::new(Store::open(&path).unwrap());
        let conversation = store.new_conversation("t", "/w", "m").unwrap();
        let session =
            with_session.then(|| store.new_session(&conversation, 1, "g", "m", "h").unwrap());
        Rig {
            db: rusqlite::Connection::open(&path).unwrap(),
            _dir: dir,
            store,
            conversation,
            session,
            tx: broadcast::channel(64).0,
            seen: Arc::new(Seen::default()),
        }
    }

    /// Attaches a view that replays from the store.
    fn attach(&self) {
        let registry = Arc::new(Registry::new());
        let run: Arc<Run> = registry
            .claim("c", Arc::new(Approvals::new()))
            .unwrap()
            .keep();
        spawn(PumpSpec {
            rx: self.tx.subscribe(),
            sink: self.seen.clone(),
            store: self.store.clone(),
            run,
            conversation: self.conversation.0.clone(),
            turn: 1,
            skip: vec![],
            replay: true,
            announce: None,
        });
    }

    fn break_reads(&self) {
        self.db
            .execute_batch(
                "ALTER TABLE events RENAME TO events_x; ALTER TABLE sessions RENAME TO sessions_x",
            )
            .unwrap();
    }

    fn repair(&self) {
        self.db
            .execute_batch(
                "ALTER TABLE events_x RENAME TO events; ALTER TABLE sessions_x RENAME TO sessions",
            )
            .unwrap();
    }

    /// Sends a stored event. A saved one is written straight to the table first, so it has its
    /// true seq; an unsaved one has none.
    fn send(&self, saved: bool, kind: EventKind, payload: Value) {
        let session = self.session.clone().unwrap_or(SessionId(String::new()));
        let seq = saved.then(|| {
            let table = if self.db.prepare("SELECT 1 FROM events").is_ok() {
                "events"
            } else {
                "events_x"
            };
            let next: i64 = self
                .db
                .query_row(
                    &format!("SELECT COALESCE(MAX(seq), 0) + 1 FROM {table} WHERE session_id = ?1"),
                    [&session.0],
                    |r| r.get(0),
                )
                .unwrap();
            self.db
                .execute(
                    &format!(
                        "INSERT INTO {table} (session_id, seq, ts, kind, payload) VALUES (?1, ?2, 1.0, ?3, ?4)"
                    ),
                    rusqlite::params![session.0, next, kind.as_str(), payload.to_string()],
                )
                .unwrap();
            next
        });
        let _ = self.tx.send(RunEvent::Stored(Arc::new(StoredEvent {
            conversation: Some(self.conversation.clone()),
            session,
            turn: 1,
            seq,
            kind,
            payload,
        })));
    }

    fn ask(&self, saved: bool, id: &str) {
        let p = json!({"phase": "ask", "call_id": id, "tool": "shell", "command": "x"});
        self.send(saved, EventKind::Approval, p);
    }

    fn answer(&self, saved: bool, id: &str) {
        let p = json!({"phase": "answer", "call_id": id, "answer": "once"});
        self.send(saved, EventKind::Approval, p);
    }

    /// Ends the run and waits for the view to be told.
    async fn close(self) -> Vec<String> {
        let seen = self.seen.clone();
        drop(self.tx);
        seen.until("run_closed").await;
        seen.all()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_event_held_while_the_store_was_unreadable_is_kept_when_it_has_no_session() {
    // The turn's session row was never written, so no event has a seq. The store is readable
    // again at the first retry, and finds no session: the held question must still show.
    let rig = Rig::new(false);
    rig.break_reads();
    rig.attach();
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.send(false, EventKind::ToolCall, json!({}));
    rig.ask(false, "c1");
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.repair();
    rig.seen.until("asked c1").await;
    let seen = rig.close().await;
    assert!(!seen.contains(&"incomplete".to_string()), "{seen:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_that_was_not_saved_comes_before_its_saved_answer_after_a_catch_up() {
    // While the store is unreadable: c1 is saved; c2's question was not saved but its answer was.
    let rig = Rig::new(true);
    rig.send(true, EventKind::Goal, json!({"workspace": "/w"}));
    rig.break_reads();
    rig.attach();
    tokio::time::sleep(Duration::from_millis(50)).await;
    rig.ask(true, "c1");
    rig.answer(true, "c1");
    rig.ask(false, "c2");
    rig.answer(true, "c2");
    rig.ask(false, "c3");
    tokio::time::sleep(Duration::from_millis(100)).await;
    rig.repair();
    rig.seen.until("asked c3").await;
    let seen = rig.close().await;
    let order: Vec<&str> = seen
        .iter()
        .map(String::as_str)
        .filter(|s| s.starts_with("asked") || s.starts_with("answered"))
        .collect();
    assert_eq!(
        order,
        [
            "asked c1",
            "answered c1",
            "asked c2",
            "answered c2",
            "asked c3"
        ],
        "{seen:?}"
    );
}
