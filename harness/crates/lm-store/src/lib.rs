//! SQLite event log: every session, request, response and tool call.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, TransactionBehavior, params};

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
    #[error("unknown event kind {0:?}")]
    UnknownKind(String),
    #[error("store lock poisoned")]
    Poisoned,
}

fn sql(context: &'static str) -> impl Fn(rusqlite::Error) -> StoreError {
    move |source| StoreError::Sqlite { context, source }
}

/// Time-ordered 26-character id: 10 chars of ms since epoch, 16 of randomness
/// (lowercase Crockford base32), so ids sort by creation time.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SessionId(pub String);

impl SessionId {
    fn generate() -> SessionId {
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
        SessionId(out)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Goal,
    ModelRequest,
    ModelResponse,
    ToolCall,
    ToolResult,
    Budget,
    Cancel,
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
            EventKind::End => "end",
        }
    }

    fn parse(s: &str) -> Result<EventKind, StoreError> {
        Ok(match s {
            "goal" => EventKind::Goal,
            "model_request" => EventKind::ModelRequest,
            "model_response" => EventKind::ModelResponse,
            "tool_call" => EventKind::ToolCall,
            "tool_result" => EventKind::ToolResult,
            "budget" => EventKind::Budget,
            "cancel" => EventKind::Cancel,
            "end" => EventKind::End,
            other => return Err(StoreError::UnknownKind(other.to_string())),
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

pub struct Store {
    conn: Mutex<Connection>,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        let conn = Connection::open(path).map_err(sql("open"))?;
        conn.busy_timeout(std::time::Duration::from_millis(5000))
            .map_err(sql("busy_timeout"))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(sql("journal_mode"))?;
        conn.execute_batch(SCHEMA).map_err(sql("create tables"))?;
        Ok(Store {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Connection>, StoreError> {
        self.conn.lock().map_err(|_| StoreError::Poisoned)
    }

    pub fn new_session(
        &self,
        goal: &str,
        model: &str,
        config_hash: &str,
    ) -> Result<SessionId, StoreError> {
        let id = SessionId::generate();
        self.lock()?
            .execute(
                "INSERT INTO sessions (id, goal, model, config_hash, status, started_at) \
                 VALUES (?1, ?2, ?3, ?4, 'running', ?5)",
                params![id.0, goal, model, config_hash, now()],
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

    pub fn timeline(&self, s: &SessionId) -> Result<Vec<EventRow>, StoreError> {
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
        let mut out = Vec::new();
        for row in rows {
            let (seq, ts, kind, payload) = row.map_err(sql("read timeline row"))?;
            out.push(EventRow {
                seq,
                ts,
                kind: EventKind::parse(&kind)?,
                payload: serde_json::from_str(&payload).map_err(|source| StoreError::Json {
                    context: "parse payload",
                    source,
                })?,
            });
        }
        Ok(out)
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

    /// Current `PRAGMA journal_mode` (used by tests).
    #[doc(hidden)]
    pub fn journal_mode(&self) -> Result<String, StoreError> {
        self.lock()?
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .map_err(sql("journal_mode"))
    }

    /// Inserts an event with an arbitrary kind string (used by tests).
    #[doc(hidden)]
    pub fn raw_insert_for_test(
        &self,
        s: &SessionId,
        _seq: i64,
        kind: &str,
        payload: &str,
    ) -> Result<i64, StoreError> {
        self.insert_raw(s, kind, payload)
    }
}
