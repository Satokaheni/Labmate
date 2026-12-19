//! SQLite event log: conversations, their sessions, requests, responses and tool calls.

mod conversations;
mod migrate;

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior, params};

pub use conversations::{ConversationId, ConversationRow, TurnRow, title_from_goal};

/// The schema this build reads and writes. Files at a higher version are refused.
pub const SCHEMA_VERSION: u32 = 1;

const SCHEMA: &str = include_str!("schema.sql");
const CROCKFORD: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("sqlite error ({context}): {source}")]
    Sqlite {
        context: &'static str,
        #[source]
        source: rusqlite::Error,
    },
    #[error("json error ({context}): {source}")]
    Json {
        context: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error(
        "store schema {found} is newer than this labmate understands ({known}); use a newer labmate"
    )]
    NewerSchema { found: u32, known: u32 },
    #[error("file error ({context}): {source}")]
    Io {
        context: &'static str,
        #[source]
        source: std::io::Error,
    },
    #[error("store lock poisoned")]
    Poisoned,
}

fn sql(context: &'static str) -> impl Fn(rusqlite::Error) -> StoreError {
    move |source| StoreError::Sqlite { context, source }
}

/// A fresh time-ordered id: 10 chars of ms since epoch, 16 of randomness
/// (lowercase Crockford base32), so ids sort by creation time.
fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let rand = |salt: u64| {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(salt ^ COUNTER.fetch_add(1, Ordering::Relaxed));
        h.finish()
    };
    let (r1, r2) = (rand(ms), rand(!ms));
    let mut out = String::with_capacity(26);
    for i in (0..10).rev() {
        out.push(CROCKFORD[((ms >> (5 * i)) & 31) as usize] as char);
    }
    for r in [r1, r2] {
        for i in (0..8).rev() {
            out.push(CROCKFORD[((r >> (5 * i)) & 31) as usize] as char);
        }
    }
    out
}

/// Time-ordered id of one session (one run of the loop).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Goal,
    ModelRequest,
    ModelResponse,
    ToolCall,
    ToolResult,
    Budget,
    Cancel,
    Guard,
    Compaction,
    Approval,
    End,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Goal => "goal",
            EventKind::ModelRequest => "model_request",
            EventKind::ModelResponse => "model_response",
            EventKind::ToolCall => "tool_call",
            EventKind::ToolResult => "tool_result",
            EventKind::Budget => "budget",
            EventKind::Cancel => "cancel",
            EventKind::Guard => "guard",
            EventKind::Compaction => "compaction",
            EventKind::Approval => "approval",
            EventKind::End => "end",
        }
    }

    /// `None` for a kind this build does not know; readers skip those.
    fn parse(s: &str) -> Option<EventKind> {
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
}

#[derive(Debug, Clone, PartialEq)]
pub struct EventRow {
    pub seq: i64,
    /// Seconds since the Unix epoch.
    pub ts: f64,
    pub kind: EventKind,
    pub payload: serde_json::Value,
}

/// A session's events, with the rows whose kind this build does not know set aside.
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    pub events: Vec<EventRow>,
    pub skipped: Vec<SkippedEvent>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedEvent {
    pub seq: i64,
    pub kind: String,
}

pub struct Store {
    conn: Mutex<Connection>,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Switches the file to WAL. SQLite returns BUSY for this switch without calling the busy
/// handler, so two first opens can race; retry for the same 5 s the busy timeout allows.
fn set_wal(conn: &Connection) -> Result<(), StoreError> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(5000);
    loop {
        match conn.pragma_update(None, "journal_mode", "WAL") {
            Ok(()) => return Ok(()),
            Err(rusqlite::Error::SqliteFailure(err, _))
                if matches!(
                    err.code,
                    rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
                ) && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(sql("journal_mode")(e)),
        }
    }
}

fn parse_payload(text: &str) -> Result<serde_json::Value, StoreError> {
    serde_json::from_str(text).map_err(|source| StoreError::Json {
        context: "parse payload",
        source,
    })
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        let mut conn = Connection::open(path).map_err(sql("open"))?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(sql("busy_timeout"))?;
        set_wal(&conn)?;
        migrate::migrate(&mut conn, path)?;
        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.conn.lock().map_err(|_| StoreError::Poisoned)
    }

    pub fn schema_version(&self) -> Result<u32, StoreError> {
        self.lock()?
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(sql("schema version"))
    }

    /// Starts turn `turn` of `conv`, with its goal.
    pub fn new_session(
        &self,
        conv: &ConversationId,
        turn: u32,
        goal: &str,
        model: &str,
        config_hash: &str,
    ) -> Result<SessionId, StoreError> {
        let id = SessionId(new_id());
        self.lock()?
            .execute(
                "INSERT INTO sessions (id, goal, model, config_hash, status, started_at, conversation_id, turn) \
                 VALUES (?1, ?2, ?3, ?4, 'running', ?5, ?6, ?7)",
                params![id.0, goal, model, config_hash, now(), conv.0, i64::from(turn)],
            )
            .map_err(sql("new_session"))?;
        Ok(id)
    }

    /// Appends an event and returns its seq (1-based, per session).
    pub fn append(
        &self,
        s: &SessionId,
        kind: EventKind,
        payload: serde_json::Value,
    ) -> Result<i64, StoreError> {
        let text = serde_json::to_string(&payload).map_err(|source| StoreError::Json {
            context: "serialize payload",
            source,
        })?;
        self.insert_raw(s, kind.as_str(), &text)
    }

    fn insert_raw(&self, s: &SessionId, kind: &str, payload: &str) -> Result<i64, StoreError> {
        let mut conn = self.lock()?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(sql("begin append"))?;
        let seq: i64 = tx
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE session_id = ?1",
                params![s.0],
                |r| r.get(0),
            )
            .map_err(sql("allocate seq"))?;
        tx.execute(
            "INSERT INTO events (session_id, seq, ts, kind, payload) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![s.0, seq, now(), kind, payload],
        )
        .map_err(sql("insert event"))?;
        tx.commit().map_err(sql("commit append"))?;
        Ok(seq)
    }

    pub fn finish(&self, s: &SessionId, status: &str) -> Result<(), StoreError> {
        self.lock()?
            .execute(
                "UPDATE sessions SET status = ?1, ended_at = ?2 WHERE id = ?3",
                params![status, now(), s.0],
            )
            .map_err(sql("finish"))?;
        Ok(())
    }

    pub fn timeline(&self, s: &SessionId) -> Result<Timeline, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT seq, ts, kind, payload FROM events WHERE session_id = ?1 ORDER BY seq")
            .map_err(sql("prepare timeline"))?;
        let rows = stmt
            .query_map(params![s.0], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(sql("query timeline"))?;
        let mut events = Vec::new();
        let mut skipped = Vec::new();
        for row in rows {
            let (seq, ts, kind, payload) = row.map_err(sql("read timeline row"))?;
            match EventKind::parse(&kind) {
                Some(kind) => events.push(EventRow {
                    seq,
                    ts,
                    kind,
                    payload: parse_payload(&payload)?,
                }),
                None => skipped.push(SkippedEvent { seq, kind }),
            }
        }
        Ok(Timeline { events, skipped })
    }

    pub fn latest_session(&self) -> Result<Option<SessionId>, StoreError> {
        let conn = self.lock()?;
        let mut stmt = conn
            .prepare("SELECT id FROM sessions ORDER BY started_at DESC, id DESC LIMIT 1")
            .map_err(sql("prepare latest"))?;
        let mut rows = stmt.query([]).map_err(sql("query latest"))?;
        match rows.next().map_err(sql("read latest"))? {
            Some(r) => Ok(Some(SessionId(r.get(0).map_err(sql("read latest id"))?))),
            None => Ok(None),
        }
    }
}
