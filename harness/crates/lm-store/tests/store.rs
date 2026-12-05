use std::sync::Arc;

use lm_store::{EventKind, Store};
use serde_json::json;

fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.db");
    (dir, path)
}

#[test]
fn append_assigns_increasing_seq() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let s = store.new_session("goal", "m", "h").unwrap();
    assert_eq!(s.0.len(), 26);
    let a = store.append(&s, EventKind::Goal, json!({"g": 1})).unwrap();
    let b = store.append(&s, EventKind::End, json!({})).unwrap();
    assert_eq!((a, b), (1, 2));
}

#[test]
fn reopen_keeps_events() {
    let (_d, p) = temp_db();
    let id = {
        let store = Store::open(&p).unwrap();
        let s = store.new_session("goal", "m", "h").unwrap();
        store.append(&s, EventKind::Goal, json!("x")).unwrap();
        store.finish(&s, "done").unwrap();
        s
    };
    let store = Store::open(&p).unwrap();
    assert_eq!(store.latest_session().unwrap(), Some(id.clone()));
    let t = store.timeline(&id).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!(t[0].kind, EventKind::Goal);
}

#[test]
fn wal_mode_is_on() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let other = rusqlite::Connection::open(&p).unwrap();
    let mode: String = other
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    drop(store);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_tasks_appending_keep_unique_seq() {
    let (_d, p) = temp_db();
    let store = Arc::new(Store::open(&p).unwrap());
    let s = store.new_session("goal", "m", "h").unwrap();
    let mut hs = vec![];
    for t in 0..2 {
        let (st, s) = (store.clone(), s.clone());
        hs.push(tokio::spawn(async move {
            for i in 0..200 {
                st.append(&s, EventKind::ToolCall, json!({"t": t, "i": i}))
                    .unwrap();
                tokio::task::yield_now().await;
            }
        }));
    }
    for h in hs {
        h.await.unwrap();
    }
    let seqs: Vec<i64> = store.timeline(&s).unwrap().iter().map(|e| e.seq).collect();
    assert_eq!(seqs, (1..=400).collect::<Vec<_>>());
}

#[test]
fn timeline_round_trips_payload_json() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let s = store.new_session("goal", "m", "h").unwrap();
    let big = "x".repeat(100_000);
    let payload = json!({"messages":[{"role":"user","content":big}],"n":1.5,"u":"é\n\"","null":null,"a":[1,[2]]});
    store
        .append(&s, EventKind::ModelRequest, payload.clone())
        .unwrap();
    let t = store.timeline(&s).unwrap();
    assert_eq!(t[0].payload, payload);
    assert!(t[0].ts > 1.0e9);
}

#[test]
fn unknown_kind_is_error_not_panic() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let s = store.new_session("goal", "m", "h").unwrap();
    let other = rusqlite::Connection::open(&p).unwrap();
    other
        .execute(
            "INSERT INTO events (session_id, seq, ts, kind, payload) VALUES (?1, 1, 0.0, 'bogus', '{}')",
            [&s.0],
        )
        .unwrap();
    assert!(store.timeline(&s).is_err());
}

#[test]
fn session_ids_sort_by_creation_and_latest_wins() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    assert_eq!(store.latest_session().unwrap(), None);
    let a = store.new_session("a", "m", "h").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3));
    let b = store.new_session("b", "m", "h").unwrap();
    assert!(a.0 < b.0);
    assert_eq!(store.latest_session().unwrap(), Some(b));
}
