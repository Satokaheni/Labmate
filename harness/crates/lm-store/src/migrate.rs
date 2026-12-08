//! Brings a store file to the current schema on open. Files from before conversations
//! (schema 0) are backed up once, then each of their sessions becomes a one-turn conversation.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, Transaction, TransactionBehavior, params};

use crate::conversations::title_from_goal;
use crate::{SCHEMA, SCHEMA_VERSION, StoreError, sql};

pub(crate) fn migrate(conn: &mut Connection, path: &Path) -> Result<(), StoreError> {
    let version = read_version(conn)?;
    refuse_newer(version)?;
    if version == 0 && has_table(conn, "sessions")? {
        back_up(conn, path)?;
    }

    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(sql("begin migration"))?;
    // Another open may have migrated the file while this one waited for the lock.
    let current = read_version(&tx)?;
    refuse_newer(current)?;
    if current == 0 {
        if has_table(&tx, "sessions")? {
            tx.execute_batch(
                "ALTER TABLE sessions ADD COLUMN conversation_id TEXT; \
                 ALTER TABLE sessions ADD COLUMN turn INTEGER;",
            )
            .map_err(sql("add session columns"))?;
        }
        tx.execute_batch(SCHEMA).map_err(sql("create schema"))?;
    }
    backfill(&tx)?;
    tx.pragma_update(None, "user_version", i64::from(SCHEMA_VERSION))
        .map_err(sql("set schema version"))?;
    tx.commit().map_err(sql("commit migration"))
}

fn read_version(conn: &Connection) -> Result<u32, StoreError> {
    conn.pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(sql("read schema version"))
}

fn refuse_newer(found: u32) -> Result<(), StoreError> {
    if found > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema {
            found,
            known: SCHEMA_VERSION,
        });
    }
    Ok(())
}

fn has_table(conn: &Connection, name: &str) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
    .map_err(sql("look for table"))
}

/// Copies a schema-0 file to `<file>.schema0.bak` before it changes. The copy is written to a
/// unique temp file and published with a hard link, so `<file>.schema0.bak` only ever names a
/// complete copy. A racing open that publishes first is fine.
fn back_up(conn: &Connection, path: &Path) -> Result<(), StoreError> {
    let bak = with_suffix(path, ".schema0.bak");
    if bak.exists() {
        return Ok(());
    }
    // Unique per process and per call: clock resolution alone can repeat within one process.
    static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = with_suffix(
        path,
        &format!(".schema0.bak.{}-{call}.tmp", std::process::id()),
    );
    let result = match conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy().as_ref()]) {
        Ok(_) => match std::fs::hard_link(&tmp, &bak) {
            Ok(()) => Ok(()),
            // Another open published first. Only a regular file counts as its complete copy.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && bak.is_file() => Ok(()),
            Err(source) => Err(StoreError::Io {
                context: "publish schema 0 backup",
                source,
            }),
        },
        Err(source) => Err(StoreError::Sqlite {
            context: "back up schema 0",
            source,
        }),
    };
    let _ = std::fs::remove_file(&tmp);
    result
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Gives each session with no conversation its own one-turn conversation. A no-op once done.
fn backfill(tx: &Transaction) -> Result<(), StoreError> {
    struct Orphan {
        id: String,
        goal: String,
        model: String,
        started: f64,
        updated: f64,
        workspace: String,
    }
    let orphans = {
        let mut stmt = tx
            .prepare(
                "SELECT s.id, COALESCE(s.goal, ''), COALESCE(s.model, ''), \
                 COALESCE(s.started_at, 0.0), COALESCE(s.ended_at, s.started_at, 0.0), \
                 (SELECT json_extract(e.payload, '$.workspace') FROM events e \
                  WHERE e.session_id = s.id AND e.seq = 1 AND e.kind = 'goal') \
                 FROM sessions s WHERE s.conversation_id IS NULL",
            )
            .map_err(sql("prepare backfill"))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(Orphan {
                    id: r.get(0)?,
                    goal: r.get(1)?,
                    model: r.get(2)?,
                    started: r.get(3)?,
                    updated: r.get(4)?,
                    workspace: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                })
            })
            .map_err(sql("query backfill"))?;
        rows.collect::<rusqlite::Result<Vec<Orphan>>>()
            .map_err(sql("read backfill"))?
    };
    for o in orphans {
        tx.execute(
            "INSERT INTO conversations (id, title, workspace, model, created_at, updated_at, turns, history) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, NULL)",
            params![
                o.id,
                title_from_goal(&o.goal),
                o.workspace,
                o.model,
                o.started,
                o.updated
            ],
        )
        .map_err(sql("insert backfilled conversation"))?;
        tx.execute(
            "UPDATE sessions SET conversation_id = ?1, turn = 1 WHERE id = ?1",
            params![o.id],
        )
        .map_err(sql("link backfilled session"))?;
    }
    Ok(())
}
