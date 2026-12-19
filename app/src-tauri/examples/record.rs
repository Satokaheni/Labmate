//! Turns one run's `events.db` into a JSON array of envelopes, for fixtures.
//!
//! cargo run --example record -- <events.db> --workspace-as <path> > out.json
//!
//! The store is opened read-only and never migrated. The trial's workspace folder is replaced
//! by `--workspace-as` in every string, so the fixture holds no personal or worktree path.

use std::error::Error;
use std::path::Path;

use labmate_app::ui_event::{UiEnvelope, from_stored};
use lm_store::EventKind;
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (db, target) = parse(&args)?;
    let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;

    let has_conversation = conn.query_row(
        "SELECT count(*) FROM pragma_table_info('sessions') WHERE name = 'conversation_id'",
        [],
        |r| r.get::<_, i64>(0),
    )? > 0;
    let session: String = conn.query_row("SELECT id FROM sessions LIMIT 1", [], |r| r.get(0))?;
    // Old stores have no conversation or turn: the session stands in for the conversation.
    let (conversation, turn) = if has_conversation {
        let row: Option<(Option<String>, Option<u32>)> = conn
            .query_row(
                "SELECT conversation_id, turn FROM sessions WHERE id = ?1",
                [&session],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (c, t) = row.unwrap_or((None, None));
        (c.unwrap_or_else(|| session.clone()), t.unwrap_or(1))
    } else {
        (session.clone(), 1)
    };

    let mut stmt = conn
        .prepare("SELECT seq, ts, kind, payload FROM events WHERE session_id = ?1 ORDER BY seq")?;
    let rows = stmt.query_map([&session], |r| {
        Ok((
            r.get::<_, Option<i64>>(0)?,
            r.get::<_, f64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;

    // The trial's own folder comes from the goal, which is the run's first event.
    let mut source_ws: Option<String> = None;
    let mut out: Vec<UiEnvelope> = Vec::new();
    for row in rows {
        let (seq, ts, kind, payload) = row?;
        let Some(kind) = kind_of(&kind) else {
            continue;
        };
        let mut payload: Value = serde_json::from_str(&payload)?;
        if kind == EventKind::Goal && source_ws.is_none() {
            source_ws = payload
                .get("workspace")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
        if let Some(from) = &source_ws {
            replace_in_strings(&mut payload, from, &target);
        }
        let event = from_stored(kind, &payload, Path::new(&target));
        out.push(UiEnvelope {
            conversation: conversation.clone(),
            session: session.clone(),
            turn,
            seq,
            at: ts,
            event,
        });
    }

    let stdout = std::io::stdout().lock();
    serde_json::to_writer_pretty(stdout, &out)?;
    println!();
    Ok(())
}

fn parse(args: &[String]) -> Result<(String, String), Box<dyn Error>> {
    let mut db = None;
    let mut target = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--workspace-as" {
            target = it.next().cloned();
        } else if db.is_none() {
            db = Some(a.clone());
        } else {
            return Err(format!("unexpected argument: {a}").into());
        }
    }
    match (db, target) {
        (Some(db), Some(target)) => Ok((db, target)),
        _ => Err("usage: record <events.db> --workspace-as <path>".into()),
    }
}

/// The store's kind text, or `None` for a kind this build does not know.
fn kind_of(s: &str) -> Option<EventKind> {
    Some(match s {
        "goal" => EventKind::Goal,
        "model_request" => EventKind::ModelRequest,
        "model_response" => EventKind::ModelResponse,
        "tool_call" => EventKind::ToolCall,
        "tool_result" => EventKind::ToolResult,
        "budget" => EventKind::Budget,
        "cancel" => EventKind::Cancel,
        "guard" => EventKind::Guard,
        "compaction" => EventKind::Compaction,
        "approval" => EventKind::Approval,
        "end" => EventKind::End,
        _ => return None,
    })
}

fn replace_in_strings(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) if s.contains(from) => *s = s.replace(from, to),
        Value::Array(items) => items
            .iter_mut()
            .for_each(|i| replace_in_strings(i, from, to)),
        Value::Object(map) => map
            .values_mut()
            .for_each(|i| replace_in_strings(i, from, to)),
        _ => {}
    }
}
