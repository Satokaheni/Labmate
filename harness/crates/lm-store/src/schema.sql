CREATE TABLE IF NOT EXISTS sessions (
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
