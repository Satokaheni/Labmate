//! Conversations: a saved chat of one or more turns, each turn a session of the loop.

use rusqlite::{OptionalExtension, Row, TransactionBehavior, params};

use crate::{EventKind, EventRow, SessionId, Store, StoreError, new_id, now, parse_payload, sql};

/// Titles are at most this many characters; longer goals are cut at a word boundary.
const TITLE_MAX_CHARS: usize = 60;
/// Cut at the last space only if it falls at or after this index, so short words don't leave a stub.
const TITLE_MIN_CUT: usize = 30;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConversationId(pub String);

/// One turn of a conversation: the session that ran it, with its goal and status. A session
/// row with no goal or status (never written by this build) reads as empty text.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnRow {
    pub session: SessionId,
    pub turn: u32,
    pub goal: String,
    pub status: String,
    /// Seconds since the epoch, as the store records times.
    pub started_at: f64,
    /// When the turn ended, `None` while it is running or if it was cut off before it ended.
    pub ended_at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ConversationRow {
    pub id: ConversationId,
    pub title: String,
    pub workspace: String,
    pub model: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub turns: u32,
}

/// A short title for a conversation, from its first goal. Counts characters, not bytes.
pub fn title_from_goal(goal: &str) -> String {
    let line = goal
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or_default();
    let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return "Untitled".into();
    }
    let chars: Vec<char> = flat.chars().collect();
    if chars.len() <= TITLE_MAX_CHARS {
        return flat;
    }
    let cut = match chars[..TITLE_MAX_CHARS].iter().rposition(|c| *c == ' ') {
        Some(i) if i >= TITLE_MIN_CUT => i,
        _ => TITLE_MAX_CHARS - 1,
    };
    let head: String = chars[..cut].iter().collect();
    format!("{}…", head.trim_end())
}

fn conversation_row(r: &Row) -> rusqlite::Result<ConversationRow> {
    Ok(ConversationRow {
        id: ConversationId(r.get(0)?),
        title: r.get(1)?,
        workspace: r.get(2)?,
        model: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
        turns: r.get(6)?,
    })
}

impl Store {
    pub fn new_conversation(
        &self,
        title: &str,
        workspace: &str,
        model: &str,
    ) -> Result<ConversationId, StoreError> {
        let id = ConversationId(new_id());
        let at = now();
        self.lock()?
            .execute(
                "INSERT INTO conversations (id, title, workspace, model, created_at, updated_at, turns) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, 0)",
                params![id.0, title, workspace, model, at],
            )
            .map_err(sql("new_conversation"))?;
        Ok(id)
    }

    /// Ends turn `s` with `status` and, in the same transaction, records the conversation's
    /// history and turn count. Returns false, keeping the newer history, when another writer
    /// already moved the conversation past `prev_turns`.
    pub fn finish_turn(
        &self,
        s: &SessionId,
        status: &str,
        conv: &ConversationId,
        prev_turns: u32,
        model: &str,
        history: &str,
    ) -> Result<bool, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql("begin finish_turn"))?;
        tx.execute(
            "UPDATE sessions SET status = ?1, ended_at = ?2 WHERE id = ?3",
            params![status, now(), s.0],
        )
        .map_err(sql("finish turn session"))?;
        let moved = tx
            .execute(
                "UPDATE conversations SET history = ?1, turns = ?2, model = ?3, updated_at = ?4 \
                 WHERE id = ?5 AND turns = ?6",
                params![
                    history,
                    i64::from(prev_turns + 1),
                    model,
                    now(),
                    conv.0,
                    i64::from(prev_turns)
                ],
            )
            .map_err(sql("finish turn conversation"))?;
        tx.commit().map_err(sql("commit finish_turn"))?;
        Ok(moved == 1)
    }

    /// The conversation and its history JSON (`None` for a migrated one-turn session).
    pub fn conversation(
        &self,
        id: &ConversationId,
    ) -> Result<Option<(ConversationRow, Option<String>)>, StoreError> {
        self.lock()?
            .query_row(
                "SELECT id, title, workspace, model, created_at, updated_at, turns, history \
                 FROM conversations WHERE id = ?1",
                params![id.0],
                |r| Ok((conversation_row(r)?, r.get::<_, Option<String>>(7)?)),
            )
            .optional()
            .map_err(sql("conversation"))
    }

    /// Newest `updated_at` first, then id descending.
    pub fn conversations(&self) -> Result<Vec<ConversationRow>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, title, workspace, model, created_at, updated_at, turns \
                 FROM conversations ORDER BY updated_at DESC, id DESC",
            )
            .map_err(sql("prepare conversations"))?;
        let rows = stmt
            .query_map([], conversation_row)
            .map_err(sql("query conversations"))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql("read conversations"))
    }

    /// The conversation's turns, by turn.
    pub fn turns(&self, id: &ConversationId) -> Result<Vec<TurnRow>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT id, turn, goal, status, started_at, ended_at FROM sessions \
                 WHERE conversation_id = ?1 ORDER BY turn, started_at, id",
            )
            .map_err(sql("prepare turns"))?;
        let rows = stmt
            .query_map(params![id.0], |r| {
                Ok(TurnRow {
                    session: SessionId(r.get(0)?),
                    turn: r.get(1)?,
                    goal: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    status: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    started_at: r.get::<_, Option<f64>>(4)?.unwrap_or_default(),
                    ended_at: r.get(5)?,
                })
            })
            .map_err(sql("query turns"))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql("read turns"))
    }

    /// The conversation's sessions, by turn.
    pub fn conversation_sessions(
        &self,
        id: &ConversationId,
    ) -> Result<Vec<(SessionId, u32)>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT id, turn FROM sessions WHERE conversation_id = ?1 ORDER BY turn, started_at, id")
            .map_err(sql("prepare conversation_sessions"))?;
        let rows = stmt
            .query_map(params![id.0], |r| {
                Ok((SessionId(r.get(0)?), r.get::<_, u32>(1)?))
            })
            .map_err(sql("query conversation_sessions"))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(sql("read conversation_sessions"))
    }

    /// Events of one kind across every turn, by turn and then seq.
    pub fn conversation_events(
        &self,
        id: &ConversationId,
        kind: EventKind,
    ) -> Result<Vec<EventRow>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare(
                "SELECT e.seq, e.ts, e.payload FROM events e \
                 JOIN sessions s ON s.id = e.session_id \
                 WHERE s.conversation_id = ?1 AND e.kind = ?2 ORDER BY s.turn, e.seq",
            )
            .map_err(sql("prepare conversation_events"))?;
        let rows = stmt
            .query_map(params![id.0, kind.as_str()], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(sql("query conversation_events"))?;
        let mut out = Vec::new();
        for row in rows {
            let (seq, ts, payload) = row.map_err(sql("read conversation_events row"))?;
            out.push(EventRow {
                seq,
                ts,
                kind,
                payload: parse_payload(&payload)?,
            });
        }
        Ok(out)
    }

    pub fn rename_conversation(
        &self,
        id: &ConversationId,
        title: &str,
    ) -> Result<bool, StoreError> {
        let changed = self
            .lock()?
            .execute(
                "UPDATE conversations SET title = ?1 WHERE id = ?2",
                params![title, id.0],
            )
            .map_err(sql("rename_conversation"))?;
        Ok(changed == 1)
    }

    /// Removes the conversation with its sessions and their events. False when no such id.
    pub fn delete_conversation(&self, id: &ConversationId) -> Result<bool, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql("begin delete_conversation"))?;
        tx.execute(
            "DELETE FROM events WHERE session_id IN \
             (SELECT id FROM sessions WHERE conversation_id = ?1)",
            params![id.0],
        )
        .map_err(sql("delete conversation events"))?;
        tx.execute(
            "DELETE FROM sessions WHERE conversation_id = ?1",
            params![id.0],
        )
        .map_err(sql("delete conversation sessions"))?;
        let removed = tx
            .execute("DELETE FROM conversations WHERE id = ?1", params![id.0])
            .map_err(sql("delete conversation"))?;
        tx.commit().map_err(sql("commit delete_conversation"))?;
        Ok(removed == 1)
    }

    /// Resolves `latest` to the newest conversation. Any other key matches an exact id first,
    /// then up to two ids that start with it.
    pub fn resolve_conversation(&self, key: &str) -> Result<Vec<ConversationId>, StoreError> {
        let conn = self.lock()?;
        let ids: Vec<String> = if key == "latest" {
            let mut stmt = conn
                .prepare("SELECT id FROM conversations ORDER BY updated_at DESC, id DESC LIMIT 1")
                .map_err(sql("prepare resolve latest"))?;
            let rows = stmt
                .query_map([], |r| r.get(0))
                .map_err(sql("query resolve latest"))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()
                .map_err(sql("read resolve latest"))?
        } else {
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM conversations WHERE substr(id, 1, length(?1)) = ?1 \
                     ORDER BY (id = ?1) DESC, updated_at DESC, id DESC LIMIT 2",
                )
                .map_err(sql("prepare resolve prefix"))?;
            let rows = stmt
                .query_map(params![key], |r| r.get(0))
                .map_err(sql("query resolve prefix"))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()
                .map_err(sql("read resolve prefix"))?
        };
        Ok(ids.into_iter().map(ConversationId).collect())
    }

    /// Marks the still-running sessions of `conv` after `after_turn` as interrupted.
    pub fn mark_interrupted(
        &self,
        conv: &ConversationId,
        after_turn: u32,
    ) -> Result<(), StoreError> {
        self.lock()?
            .execute(
                "UPDATE sessions SET status = 'interrupted' \
                 WHERE conversation_id = ?1 AND turn > ?2 AND status = 'running'",
                params![conv.0, i64::from(after_turn)],
            )
            .map_err(sql("mark_interrupted"))?;
        Ok(())
    }
}
