CREATE TABLE schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at INTEGER NOT NULL
);
CREATE TABLE conversations (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    source_key TEXT,
    title TEXT NOT NULL,
    source_url TEXT,
    created_at INTEGER,
    captured_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    capture_state TEXT NOT NULL,
    UNIQUE(provider, source_kind, source_key)
);
CREATE TABLE capture_aliases (
    provider TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    session_key TEXT NOT NULL,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    PRIMARY KEY(provider, source_kind, session_key)
);
CREATE TABLE messages (
    id TEXT PRIMARY KEY,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    source_message_key TEXT,
    ordinal INTEGER NOT NULL,
    role TEXT NOT NULL,
    content TEXT NOT NULL,
    content_hash TEXT NOT NULL,
    revision INTEGER NOT NULL,
    status TEXT NOT NULL,
    created_at INTEGER,
    captured_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(conversation_id, source_message_key)
);
CREATE INDEX messages_by_conversation ON messages(conversation_id, ordinal, id);
CREATE TABLE chunks (
    rowid INTEGER PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    chunk_index INTEGER NOT NULL,
    start_offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL,
    text TEXT NOT NULL,
    model_id TEXT NOT NULL,
    UNIQUE(message_id, revision, chunk_index, model_id)
);
CREATE TABLE index_jobs (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    state TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,
    UNIQUE(message_id, revision)
);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
