CREATE TABLE IF NOT EXISTS conversations (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    workspace TEXT NOT NULL,
    model TEXT NOT NULL,
    created_at REAL NOT NULL,
    updated_at REAL NOT NULL,
    turns INTEGER NOT NULL DEFAULT 0,
    history TEXT
);
CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    goal TEXT,
    model TEXT,
    config_hash TEXT,
    status TEXT,
    started_at REAL,
    ended_at REAL,
    conversation_id TEXT,
    turn INTEGER
);
CREATE INDEX IF NOT EXISTS sessions_by_conversation ON sessions (conversation_id, turn);
CREATE TABLE IF NOT EXISTS events (
    session_id TEXT,
    seq INTEGER,
    ts REAL,
    kind TEXT,
    payload TEXT,
    PRIMARY KEY (session_id, seq)
);
