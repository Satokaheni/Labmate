use lm_store::{EventKind, SkippedEvent, Store, title_from_goal};
use serde_json::json;

fn temp_db() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.db");
    (dir, path)
}

fn status(path: &std::path::Path, id: &lm_store::SessionId) -> String {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.query_row("SELECT status FROM sessions WHERE id = ?1", [&id.0], |r| {
        r.get(0)
    })
    .unwrap()
}

fn sleep_ms() {
    std::thread::sleep(std::time::Duration::from_millis(3));
}

#[test]
fn title_from_goal_shortens_on_a_word_boundary() {
    assert_eq!(
        title_from_goal("Fix the failing test in parser.rs"),
        "Fix the failing test in parser.rs"
    );
    assert_eq!(
        title_from_goal("  \n  Summarise   the\tlogs  \nsecond line"),
        "Summarise the logs"
    );
    assert_eq!(
        title_from_goal(
            "Add a retry with exponential backoff to every HTTP call the fetcher makes, then rerun the suite"
        ),
        "Add a retry with exponential backoff to every HTTP call the…"
    );
    assert_eq!(
        title_from_goal(
            "Réparer le test qui échoue dans le module d’analyse syntaxique, puis relancer la suite"
        ),
        "Réparer le test qui échoue dans le module d’analyse…"
    );
    assert_eq!(
        title_from_goal(&"a".repeat(80)),
        format!("{}…", "a".repeat(59))
    );
    assert_eq!(title_from_goal("   \n\t "), "Untitled");
}

#[test]
fn finish_turn_records_history_and_turns() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let s1 = store.new_session(&c, 1, "first", "qwen", "h").unwrap();
    let s2 = store.new_session(&c, 2, "second", "qwen", "h").unwrap();
    assert!(store.finish_turn(&s1, "done", &c, 0, "qwen", "a").unwrap());
    assert!(
        store
            .finish_turn(&s2, "blocked", &c, 1, "qwen", "b")
            .unwrap()
    );

    let (row, history) = store.conversation(&c).unwrap().unwrap();
    assert_eq!(row.turns, 2);
    assert_eq!(row.model, "qwen");
    assert_eq!(history.as_deref(), Some("b"));
    assert!(row.updated_at >= row.created_at);
    assert_eq!(
        store.conversation_sessions(&c).unwrap(),
        vec![(s1.clone(), 1), (s2.clone(), 2)]
    );
    assert_eq!(status(&p, &s1), "done");
    assert_eq!(status(&p, &s2), "blocked");
}

#[test]
fn finish_turn_with_a_stale_turn_count_keeps_the_newer_history() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let s1 = store.new_session(&c, 1, "first", "qwen", "h").unwrap();
    let s2 = store.new_session(&c, 2, "second", "qwen", "h").unwrap();
    store.finish_turn(&s1, "done", &c, 0, "qwen", "a").unwrap();
    store
        .finish_turn(&s2, "blocked", &c, 1, "qwen", "b")
        .unwrap();

    let s3 = store.new_session(&c, 3, "third", "qwen", "h").unwrap();
    assert!(
        !store
            .finish_turn(&s3, "done", &c, 1, "qwen", "stale")
            .unwrap()
    );

    let (row, history) = store.conversation(&c).unwrap().unwrap();
    assert_eq!(history.as_deref(), Some("b"));
    assert_eq!(row.turns, 2);
    assert_eq!(status(&p, &s3), "done");
}

#[test]
fn resolve_conversation_by_id_prefix_and_latest() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c1 = store.new_conversation("one", "ws", "m").unwrap();
    sleep_ms();
    let c2 = store.new_conversation("two", "ws", "m").unwrap();
    sleep_ms();
    let c3 = store.new_conversation("three", "ws", "m").unwrap();

    assert_eq!(store.resolve_conversation(&c2.0).unwrap(), vec![c2.clone()]);
    assert_eq!(
        store.resolve_conversation(&c2.0[..12]).unwrap(),
        vec![c2.clone()]
    );
    assert_eq!(store.resolve_conversation("").unwrap().len(), 2);
    assert_eq!(store.resolve_conversation("latest").unwrap(), vec![c3]);
    assert_eq!(
        store.resolve_conversation("nonexistent-key").unwrap(),
        vec![]
    );
    drop(c1);
}

#[test]
fn mark_interrupted_only_touches_running_sessions_after_the_turn() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let s1 = store.new_session(&c, 1, "one", "m", "h").unwrap();
    store.finish(&s1, "done").unwrap();
    let s2 = store.new_session(&c, 2, "two", "m", "h").unwrap();
    let s3 = store.new_session(&c, 3, "three", "m", "h").unwrap();

    store.mark_interrupted(&c, 2).unwrap();

    assert_eq!(status(&p, &s1), "done");
    assert_eq!(status(&p, &s2), "running");
    assert_eq!(status(&p, &s3), "interrupted");
}

#[test]
fn conversations_list_newest_first() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let a = store.new_conversation("a", "ws", "m").unwrap();
    let b = store.new_conversation("b", "ws", "m").unwrap();
    let c = store.new_conversation("c", "ws", "m").unwrap();
    // Saving in the order b, c, a makes updated_at differ from creation order (a, b, c).
    for conv in [&b, &c, &a] {
        sleep_ms();
        let s = store.new_session(conv, 1, "goal", "m", "h").unwrap();
        store
            .finish_turn(&s, "done", conv, 0, "m", "history")
            .unwrap();
    }

    let ids: Vec<_> = store
        .conversations()
        .unwrap()
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(ids, vec![a, c, b]);
}

#[test]
fn rename_and_delete() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("old", "ws", "m").unwrap();
    let s = store.new_session(&c, 1, "goal", "m", "h").unwrap();
    store
        .append(&s, EventKind::Goal, json!({"goal": "goal"}))
        .unwrap();
    store.finish(&s, "done").unwrap();

    assert!(store.rename_conversation(&c, "new").unwrap());
    assert_eq!(store.conversation(&c).unwrap().unwrap().0.title, "new");

    assert!(store.delete_conversation(&c).unwrap());
    assert!(store.conversation(&c).unwrap().is_none());
    assert!(store.conversation_sessions(&c).unwrap().is_empty());
    assert!(store.timeline(&s).unwrap().events.is_empty());

    assert!(!store.delete_conversation(&c).unwrap());
    assert!(!store.rename_conversation(&c, "again").unwrap());
}

#[test]
fn conversation_events_filters_by_kind_across_turns() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let s1 = store.new_session(&c, 1, "g1", "m", "h").unwrap();
    let s2 = store.new_session(&c, 2, "g2", "m", "h").unwrap();
    // Turn 2 is written first: results must still follow turn order.
    store
        .append(&s2, EventKind::Goal, json!({"goal": "g2"}))
        .unwrap();
    store
        .append(&s2, EventKind::ToolCall, json!({"name": "x"}))
        .unwrap();
    store
        .append(&s1, EventKind::Goal, json!({"goal": "g1"}))
        .unwrap();
    store
        .append(&s1, EventKind::ToolCall, json!({"name": "y"}))
        .unwrap();

    let goals: Vec<&str> = store
        .conversation_events(&c, EventKind::Goal)
        .unwrap()
        .iter()
        .map(|e| e.payload["goal"].as_str().unwrap().to_string())
        .map(|g| if g == "g1" { "g1" } else { "g2" })
        .collect();
    assert_eq!(goals, vec!["g1", "g2"]);
    assert_eq!(
        store
            .conversation_events(&c, EventKind::ToolCall)
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn timeline_skips_unknown_kinds() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let s = store.new_session(&c, 1, "goal", "m", "h").unwrap();
    store
        .append(&s, EventKind::Goal, json!({"goal": "goal"}))
        .unwrap();
    let other = rusqlite::Connection::open(&p).unwrap();
    other
        .execute(
            "INSERT INTO events (session_id, seq, ts, kind, payload) VALUES (?1, 2, 0.0, 'jobs', '{}')",
            [&s.0],
        )
        .unwrap();

    let t = store.timeline(&s).unwrap();
    assert_eq!(t.events.len(), 1);
    assert_eq!(t.events[0].kind, EventKind::Goal);
    assert_eq!(
        t.skipped,
        vec![SkippedEvent {
            seq: 2,
            kind: "jobs".into()
        }]
    );
}

#[test]
fn turns_lists_each_turn_of_one_conversation_by_turn() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let other = store.new_conversation("other", "ws", "m").unwrap();
    let s1 = store.new_session(&c, 1, "first goal", "m", "h").unwrap();
    store.new_session(&other, 1, "elsewhere", "m", "h").unwrap();
    let s2 = store.new_session(&c, 2, "second goal", "m", "h").unwrap();
    assert!(store.finish_turn(&s1, "done", &c, 0, "m", "a").unwrap());

    let turns = store.turns(&c).unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].session, s1);
    assert_eq!(turns[0].turn, 1);
    assert_eq!(turns[0].goal, "first goal");
    assert_eq!(turns[0].status, "done");
    assert!(turns[0].started_at > 0.0);
    assert_eq!(turns[1].session, s2);
    assert_eq!(turns[1].turn, 2);
    assert_eq!(turns[1].goal, "second goal");
    assert_eq!(turns[1].status, "running");
    // A turn that hasn't ended has no end time; one that has, ended after it started.
    assert_eq!(turns[1].ended_at, None);
    assert!(turns[0].ended_at.unwrap() >= turns[0].started_at);
}

#[test]
fn turns_that_share_a_number_come_in_a_fixed_order() {
    // After a lost race two sessions have the same turn number: the earlier start comes first,
    // and a tie in start time is broken by id, so the order is the same on every read.
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    let c = store.new_conversation("chat", "ws", "m").unwrap();
    let a = store.new_session(&c, 1, "a", "m", "h").unwrap();
    let b = store.new_session(&c, 1, "b", "m", "h").unwrap();
    let conn = rusqlite::Connection::open(&p).unwrap();
    conn.execute("UPDATE sessions SET started_at = 100.0", [])
        .unwrap();
    let mut ids = vec![a.clone(), b.clone()];
    ids.sort_by(|x, y| x.0.cmp(&y.0));
    let got: Vec<_> = store
        .turns(&c)
        .unwrap()
        .into_iter()
        .map(|t| t.session)
        .collect();
    assert_eq!(got, ids);
    // Later start, later place, whatever the ids say.
    conn.execute(
        "UPDATE sessions SET started_at = 50.0 WHERE id = ?1",
        [&ids[1].0],
    )
    .unwrap();
    let got: Vec<_> = store
        .turns(&c)
        .unwrap()
        .into_iter()
        .map(|t| t.session)
        .collect();
    assert_eq!(got, vec![ids[1].clone(), ids[0].clone()]);
}
