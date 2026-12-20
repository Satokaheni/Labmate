//! The pump's catch-up, driven by hand: events go straight into `take` and `catch_up`, and the
//! store's tables are renamed away and back, so no test waits on a timer.

use std::sync::Arc;

use lm_core::events::{RunEvent, StoredEvent};
use lm_model::Delta;
use lm_store::{ConversationId, EventKind, SessionId, Store};
use serde_json::{Value, json};
use tokio::sync::broadcast;

use super::{Pump, PumpSpec, Sink};
use crate::approvals::Approvals;
use crate::run::Registry;
use crate::ui_event::{UiEnvelope, UiEvent};

struct Null;

impl Sink for Null {
    fn send(&self, _: Vec<UiEnvelope>) -> bool {
        true
    }
}

struct Rig {
    _dir: tempfile::TempDir,
    store: Arc<Store>,
    db: rusqlite::Connection,
    conversation: ConversationId,
    session: Option<SessionId>,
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
        }
    }

    /// A pump for the turn, as an attached view has it.
    fn pump(&self) -> Pump {
        let registry = Arc::new(Registry::new());
        let run = registry
            .claim("c", Arc::new(Approvals::new()))
            .unwrap()
            .keep();
        Pump::new(PumpSpec {
            rx: broadcast::channel(1).1,
            sink: Arc::new(Null),
            store: self.store.clone(),
            run,
            conversation: self.conversation.0.clone(),
            turn: 1,
            skip: vec![],
            replay: true,
            announce: None,
        })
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

    /// A stored event. A saved one is written straight to the table first, so it has its true
    /// seq; an unsaved one has none.
    fn event(&self, saved: bool, kind: EventKind, payload: Value) -> RunEvent {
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
        RunEvent::Stored(Arc::new(StoredEvent {
            conversation: Some(self.conversation.clone()),
            session,
            turn: 1,
            seq,
            kind,
            payload,
        }))
    }

    fn ask(&self, saved: bool, id: &str) -> RunEvent {
        let p = json!({"phase": "ask", "call_id": id, "tool": "shell", "command": "x"});
        self.event(saved, EventKind::Approval, p)
    }

    fn answer(&self, saved: bool, id: &str) -> RunEvent {
        let p = json!({"phase": "answer", "call_id": id, "answer": "once"});
        self.event(saved, EventKind::Approval, p)
    }

    fn delta(&self, text: &str) -> RunEvent {
        RunEvent::Delta {
            session: self.session.clone().unwrap_or(SessionId(String::new())),
            delta: Delta::Text(text.into()),
        }
    }
}

/// What the pump has queued for the view, as short words.
fn words(pump: &Pump) -> Vec<String> {
    pump.batch
        .iter()
        .filter_map(|e| match &e.event {
            UiEvent::ApprovalAsked { call_id, .. } => Some(format!("asked {call_id}")),
            UiEvent::ApprovalAnswered { call_id, .. } => Some(format!("answered {call_id}")),
            UiEvent::TextDelta { text } => Some(format!("text {text}")),
            UiEvent::Incomplete => Some("incomplete".into()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn an_event_held_while_the_store_was_unreadable_is_kept_when_it_has_no_session() {
    // The turn's session row was never written, so no event has a seq. The store is readable
    // again at the first retry, and finds no session: the held question must still show.
    let rig = Rig::new(false);
    rig.break_reads();
    let mut pump = rig.pump();
    pump.catch_up(false).await;
    assert!(pump.owed);
    pump.take(rig.event(false, EventKind::ToolCall, json!({})));
    pump.take(rig.ask(false, "c1"));
    assert!(words(&pump).is_empty(), "held while the catch-up is owed");
    rig.repair();
    pump.catch_up(false).await;
    assert!(!pump.owed);
    assert_eq!(words(&pump), ["asked c1"]);
}

#[tokio::test]
async fn a_question_that_was_not_saved_comes_before_its_saved_answer_after_a_catch_up() {
    // While the store is unreadable: c1 is saved; c2's question was not saved but its answer was.
    let rig = Rig::new(true);
    rig.event(true, EventKind::Goal, json!({"workspace": "/w"}));
    rig.break_reads();
    let mut pump = rig.pump();
    pump.catch_up(false).await;
    for event in [
        rig.ask(true, "c1"),
        rig.answer(true, "c1"),
        rig.ask(false, "c2"),
        rig.answer(true, "c2"),
        rig.ask(false, "c3"),
    ] {
        pump.take(event);
    }
    rig.repair();
    pump.catch_up(false).await;
    assert_eq!(
        words(&pump),
        [
            "asked c1",
            "answered c1",
            "asked c2",
            "answered c2",
            "asked c3"
        ]
    );
}

/// A reply began while the store was unreadable: the held request that starts it is not saved,
/// and its first words were dropped. After the catch-up the rest of that reply must not show
/// without its start.
async fn a_reply_that_lost_its_first_words_stays_hidden(with_session: bool) {
    let rig = Rig::new(with_session);
    rig.break_reads();
    let mut pump = rig.pump();
    pump.catch_up(false).await;
    pump.take(rig.event(false, EventKind::ModelRequest, json!({})));
    pump.take(rig.delta("one "));
    assert!(pump.dropped_delta);
    rig.repair();
    pump.catch_up(false).await;
    assert!(!pump.owed);
    pump.take(rig.delta("two "));
    assert!(
        !words(&pump).iter().any(|w| w.starts_with("text")),
        "{:?}",
        words(&pump)
    );
}

#[tokio::test]
async fn words_dropped_before_a_held_request_stay_hidden_when_the_turn_has_no_session() {
    a_reply_that_lost_its_first_words_stays_hidden(false).await;
}

#[tokio::test]
async fn words_dropped_before_a_held_request_stay_hidden_when_the_turn_has_a_session() {
    a_reply_that_lost_its_first_words_stays_hidden(true).await;
}

/// Opens a question on the run's `Approvals`, as the agent does when it waits for an answer.
async fn open_question(pump: &Pump, id: &str) {
    use lm_core::permissions::{ApprovalRequest, Approver};
    let approvals = pump.run.approvals.clone();
    let req = ApprovalRequest {
        call_id: id.into(),
        tool: "shell".into(),
        command: "x".into(),
        folder: "/w".into(),
    };
    tokio::spawn(async move { approvals.ask(&req).await });
    tokio::task::yield_now().await;
    while pump.run.approvals.open_questions().is_empty() {
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn a_question_that_opens_after_the_replay_is_resent_by_the_next_catch_up() {
    // The attach read the store before the question opened, and its write was lost.
    let rig = Rig::new(true);
    rig.event(true, EventKind::Goal, json!({"workspace": "/w"}));
    let mut pump = rig.pump();
    pump.run
        .lost_writes
        .store(true, std::sync::atomic::Ordering::SeqCst);
    pump.catch_up(false).await;
    assert_eq!(words(&pump), ["incomplete"]);
    open_question(&pump, "c1").await;
    // An event from before the question reaches the view after it would have been sent, and the
    // view clears the card on it: the catch-up that follows sends the question last.
    pump.take(rig.event(true, EventKind::ToolCall, json!({})));
    pump.catch_up(true).await;
    assert_eq!(words(&pump), ["incomplete", "asked c1"]);
    // Its stored event, if one still arrives, is not dropped: it is the one the view keeps.
    pump.take(rig.ask(true, "c1"));
    assert_eq!(words(&pump), ["incomplete", "asked c1", "asked c1"]);
}

#[tokio::test]
async fn nothing_is_resent_when_no_write_was_lost() {
    let rig = Rig::new(true);
    rig.event(true, EventKind::Goal, json!({"workspace": "/w"}));
    let mut pump = rig.pump();
    pump.catch_up(false).await;
    open_question(&pump, "c1").await;
    pump.catch_up(true).await;
    assert!(words(&pump).is_empty(), "{:?}", words(&pump));
}
