use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use lm_store::{EventKind, SCHEMA_VERSION, SessionId, Store, StoreError, title_from_goal};
use rusqlite::Connection;
use serde_json::{Value, json};

/// The schema-0 text the S3 binary created (`harness/crates/lm-store/src/schema.sql` at d0762b0).
const S3_SCHEMA: &str = r#"CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    goal TEXT,
    model TEXT,
    config_hash TEXT,
    status TEXT,
    started_at REAL,
    ended_at REAL
);
CREATE TABLE IF NOT EXISTS events (
    session_id TEXT,
    seq INTEGER,
    ts REAL,
    kind TEXT,
    payload TEXT,
    PRIMARY KEY (session_id, seq)
);
"#;

fn temp_db() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("events.db");
    (dir, path)
}

/// Writes one session the way the S3 binary did: a sessions row plus its events.
fn s3_session(conn: &Connection, id: &str, goal: &str, events: &[(i64, &str, Value)]) {
    conn.execute(
        "INSERT INTO sessions (id, goal, model, config_hash, status, started_at, ended_at) \
         VALUES (?1, ?2, 'm', 'h', 'done', 100.0, 105.0)",
        rusqlite::params![id, goal],
    )
    .unwrap();
    for (seq, kind, payload) in events {
        conn.execute(
            "INSERT INTO events (session_id, seq, ts, kind, payload) VALUES (?1, ?2, 100.5, ?3, ?4)",
            rusqlite::params![id, seq, kind, payload.to_string()],
        )
        .unwrap();
    }
}

/// A schema-0 file with two sessions: the first has a goal with a workspace, the second a goal
/// without one, plus an end event each.
fn schema_0_store(path: &Path) {
    let conn = Connection::open(path).unwrap();
    conn.execute_batch(S3_SCHEMA).unwrap();
    s3_session(
        &conn,
        "01aaaaaaaaaaaaaaaaaaaaaaaa",
        "Fix the parser test",
        &[
            (
                1,
                "goal",
                json!({"goal": "Fix the parser test", "workspace": "/work/a"}),
            ),
            (2, "end", json!({"status": "done", "stats": {}})),
        ],
    );
    s3_session(
        &conn,
        "01bbbbbbbbbbbbbbbbbbbbbbbb",
        "Summarise the logs",
        &[(2, "end", json!({"status": "done", "stats": {}}))],
    );
}

#[test]
fn fresh_store_is_schema_1() {
    let (_d, p) = temp_db();
    let store = Store::open(&p).unwrap();
    assert_eq!(SCHEMA_VERSION, 1);
    assert_eq!(store.schema_version().unwrap(), 1);
}

#[test]
fn schema_0_sessions_become_one_turn_conversations() {
    let (_d, p) = temp_db();
    schema_0_store(&p);
    let store = Store::open(&p).unwrap();
    assert_eq!(store.schema_version().unwrap(), 1);

    let convs = store.conversations().unwrap();
    assert_eq!(convs.len(), 2);
    let ids: Vec<&str> = convs.iter().map(|c| c.id.0.as_str()).collect();
    assert!(ids.contains(&"01aaaaaaaaaaaaaaaaaaaaaaaa"));
    assert!(ids.contains(&"01bbbbbbbbbbbbbbbbbbbbbbbb"));

    let first = store
        .conversation(&lm_store::ConversationId(
            "01aaaaaaaaaaaaaaaaaaaaaaaa".into(),
        ))
        .unwrap()
        .unwrap();
    assert_eq!(first.0.title, title_from_goal("Fix the parser test"));
    assert_eq!(first.0.workspace, "/work/a");
    assert_eq!(first.0.turns, 1);
    assert_eq!(first.1, None);

    let session = SessionId("01aaaaaaaaaaaaaaaaaaaaaaaa".into());
    let t = store.timeline(&session).unwrap();
    assert_eq!(t.events.len(), 2);
    assert_eq!(t.events[0].kind, EventKind::Goal);
    assert_eq!(t.events[0].payload["workspace"], "/work/a");
}

#[test]
fn schema_0_session_without_a_goal_event_gets_an_empty_workspace() {
    let (_d, p) = temp_db();
    schema_0_store(&p);
    let store = Store::open(&p).unwrap();
    let (row, _) = store
        .conversation(&lm_store::ConversationId(
            "01bbbbbbbbbbbbbbbbbbbbbbbb".into(),
        ))
        .unwrap()
        .unwrap();
    assert_eq!(row.workspace, "");
    assert_eq!(row.title, title_from_goal("Summarise the logs"));
    assert_eq!(row.turns, 1);
}

#[test]
fn migrating_a_schema_0_store_leaves_a_backup() {
    let (d, p) = temp_db();
    schema_0_store(&p);
    let _store = Store::open(&p).unwrap();

    let backup = d.path().join("events.db.schema0.bak");
    assert!(backup.is_file());
    let old = Connection::open(&backup).unwrap();
    let version: i64 = old
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 0);
    let sessions: i64 = old
        .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sessions, 2);
}

#[test]
fn an_existing_backup_does_not_block_the_migration() {
    let (d, p) = temp_db();
    schema_0_store(&p);
    let backup = d.path().join("events.db.schema0.bak");
    std::fs::write(&backup, b"an earlier copy").unwrap();

    let store = Store::open(&p).unwrap();
    assert_eq!(store.schema_version().unwrap(), 1);
    assert_eq!(store.conversations().unwrap().len(), 2);
    assert_eq!(std::fs::read(&backup).unwrap(), b"an earlier copy");
}

#[cfg(unix)]
#[test]
fn a_failed_backup_fails_the_open_and_leaves_the_store_at_schema_0() {
    let (d, p) = temp_db();
    schema_0_store(&p);
    // A dangling symlink: the backup path looks absent, so the copy runs, but nothing real is
    // published there, so the open must fail rather than skip the backup.
    let backup = d.path().join("events.db.schema0.bak");
    std::os::unix::fs::symlink(d.path().join("missing/dir/copy.db"), &backup).unwrap();

    let err = Store::open(&p)
        .err()
        .expect("a failed backup must fail the open");
    assert!(matches!(
        err,
        StoreError::Io {
            context: "publish schema 0 backup",
            ..
        }
    ));

    let conn = Connection::open(&p).unwrap();
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 0);
    let conversation_column: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('sessions') WHERE name = 'conversation_id'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(conversation_column, 0);
}

#[test]
fn fresh_store_makes_no_backup() {
    let (d, p) = temp_db();
    let _store = Store::open(&p).unwrap();
    assert!(!d.path().join("events.db.schema0.bak").exists());
}

#[test]
fn sessions_written_by_an_older_labmate_are_picked_up() {
    let (_d, p) = temp_db();
    {
        let _store = Store::open(&p).unwrap();
    }
    {
        // An S3 binary writing into a schema-1 file leaves conversation_id NULL.
        let conn = Connection::open(&p).unwrap();
        conn.execute(
            "INSERT INTO sessions (id, goal, model, config_hash, status, started_at, ended_at) \
             VALUES ('01oldsession0000000000000', 'old goal', 'm', 'h', 'done', 1.0, 2.0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events (session_id, seq, ts, kind, payload) \
             VALUES ('01oldsession0000000000000', 1, 1.0, 'goal', '{\"goal\":\"old goal\",\"workspace\":\"/w\"}')",
            [],
        )
        .unwrap();
    }
    let store = Store::open(&p).unwrap();
    let id = lm_store::ConversationId("01oldsession0000000000000".into());
    let (row, history) = store.conversation(&id).unwrap().unwrap();
    assert_eq!(row.turns, 1);
    assert_eq!(row.workspace, "/w");
    assert_eq!(row.title, "old goal");
    assert_eq!(history, None);
    assert_eq!(
        store.conversation_sessions(&id).unwrap(),
        vec![(SessionId("01oldsession0000000000000".into()), 1)]
    );
}

#[test]
fn migration_runs_once_when_two_opens_race() {
    let (_d, p) = temp_db();
    let conn = Connection::open(&p).unwrap();
    conn.execute_batch(S3_SCHEMA).unwrap();
    for i in 0..3 {
        s3_session(
            &conn,
            &format!("01race{i:020}"),
            "goal",
            &[(1, "goal", json!({"goal": "goal", "workspace": "/w"}))],
        );
    }
    drop(conn);

    let barrier = Arc::new(Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let (p, barrier) = (p.clone(), barrier.clone());
            std::thread::spawn(move || {
                barrier.wait();
                Store::open(&p).map(|_| ())
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap().unwrap();
    }

    let store = Store::open(&p).unwrap();
    assert_eq!(store.conversations().unwrap().len(), 3);
    assert_eq!(store.schema_version().unwrap(), 1);
}

#[test]
fn racing_opens_of_a_wal_store_keep_one_complete_backup() {
    const SESSIONS: usize = 2000;
    for iteration in 0..30 {
        let (d, p) = temp_db();
        {
            let conn = Connection::open(&p).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.execute_batch(S3_SCHEMA).unwrap();
            conn.execute_batch("BEGIN").unwrap();
            for i in 0..SESSIONS {
                s3_session(
                    &conn,
                    &format!("01wal{i:021}"),
                    "goal",
                    &[(1, "goal", json!({"goal": "goal", "workspace": "/w"}))],
                );
            }
            conn.execute_batch("COMMIT").unwrap();
        }

        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = (0..2)
            .map(|_| {
                let (p, barrier) = (p.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    Store::open(&p).map(|s| s.conversations().unwrap().len())
                })
            })
            .collect();
        for h in handles {
            let count = h
                .join()
                .unwrap()
                .unwrap_or_else(|e| panic!("iteration {iteration}: open failed: {e}"));
            assert_eq!(count, SESSIONS, "iteration {iteration}");
        }

        let backup = d.path().join("events.db.schema0.bak");
        let old = Connection::open(&backup).unwrap();
        let version: i64 = old
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        let sessions: i64 = old
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 0, "iteration {iteration}");
        assert_eq!(sessions as usize, SESSIONS, "iteration {iteration}");

        let leftovers: Vec<_> = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "iteration {iteration}: {leftovers:?}");
    }
}

#[test]
fn newer_schema_is_refused() {
    let (_d, p) = temp_db();
    {
        let conn = Connection::open(&p).unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
    }
    let err = match Store::open(&p) {
        Err(e) => e,
        Ok(_) => panic!("a store from a newer labmate must be refused"),
    };
    assert!(matches!(
        err,
        StoreError::NewerSchema { found: 2, known: 1 }
    ));
    assert_eq!(
        err.to_string(),
        "store schema 2 is newer than this labmate understands (1); use a newer labmate"
    );
}
