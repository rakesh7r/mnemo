CREATE TABLE boards (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    color TEXT NOT NULL DEFAULT 'blue',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    archived_at INTEGER
);
CREATE TABLE board_conversations (
    board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    added_at INTEGER NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('manual','suggested')),
    PRIMARY KEY (board_id, conversation_id)
);
CREATE INDEX board_membership_by_conversation ON board_conversations(conversation_id);
CREATE TABLE board_pins (
    id TEXT PRIMARY KEY,
    board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    start_offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL CHECK(end_offset > start_offset AND start_offset >= 0),
    position INTEGER NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX board_pins_position ON board_pins(board_id, position, id);
CREATE INDEX board_pins_by_message ON board_pins(message_id);
CREATE TABLE knowledge_items (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('idea','plan','decision','task','question','note')),
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('manual','extracted')),
    review_state TEXT NOT NULL CHECK(review_state IN ('suggested','confirmed','rejected','stale')),
    task_state TEXT CHECK(task_state IN ('open','in_progress','done','dismissed')
                          AND kind = 'task' AND review_state = 'confirmed'),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    due_at INTEGER,
    superseded_by TEXT REFERENCES knowledge_items(id) ON DELETE SET NULL
);
CREATE TABLE knowledge_sources (
    item_id TEXT NOT NULL REFERENCES knowledge_items(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    start_offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL CHECK(end_offset > start_offset AND start_offset >= 0),
    PRIMARY KEY(item_id,message_id,revision,start_offset,end_offset)
);
CREATE INDEX knowledge_sources_by_message ON knowledge_sources(message_id);
CREATE TABLE board_items (
    board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL REFERENCES knowledge_items(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY(board_id,item_id)
);
CREATE INDEX board_items_position ON board_items(board_id, position, item_id);
CREATE INDEX board_items_by_item ON board_items(item_id);
CREATE TABLE board_suggestions (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    state TEXT NOT NULL CHECK(state IN ('suggested','accepted','dismissed')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE suggestion_members (
    suggestion_id TEXT NOT NULL REFERENCES board_suggestions(id) ON DELETE CASCADE,
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    score REAL NOT NULL,
    PRIMARY KEY(suggestion_id,conversation_id)
);
CREATE INDEX suggestion_members_by_conversation ON suggestion_members(conversation_id);
CREATE TABLE board_summaries (
    board_id TEXT PRIMARY KEY REFERENCES boards(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    input_fingerprint TEXT NOT NULL,
    model_id TEXT NOT NULL,
    state TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE summary_sources (
    board_id TEXT NOT NULL REFERENCES board_summaries(board_id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    PRIMARY KEY(board_id,message_id,revision)
);
CREATE INDEX summary_sources_by_message ON summary_sources(message_id);
CREATE TABLE rediscovery_state (
    id TEXT PRIMARY KEY,
    fingerprint TEXT NOT NULL UNIQUE,
    state TEXT NOT NULL CHECK(state IN ('snoozed','dismissed')),
    snoozed_until INTEGER,
    updated_at INTEGER NOT NULL
);
CREATE TABLE extraction_jobs (
    id TEXT PRIMARY KEY,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    model_id TEXT NOT NULL,
    consent_generation INTEGER NOT NULL,
    state TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL DEFAULT 0,
    error_code TEXT,
    UNIQUE(message_id,revision,model_id,consent_generation)
);
CREATE VIRTUAL TABLE knowledge_fts USING fts5(title, body, tokenize = 'unicode61');
CREATE TRIGGER knowledge_add_fts AFTER INSERT ON knowledge_items
WHEN NEW.review_state = 'confirmed' BEGIN
    INSERT INTO knowledge_fts(rowid,title,body) VALUES(NEW.rowid,NEW.title,NEW.body);
END;
CREATE TRIGGER knowledge_update_fts AFTER UPDATE OF title,body,review_state ON knowledge_items BEGIN
    DELETE FROM knowledge_fts WHERE rowid = OLD.rowid;
    INSERT INTO knowledge_fts(rowid,title,body)
    SELECT NEW.rowid,NEW.title,NEW.body WHERE NEW.review_state = 'confirmed';
END;
CREATE TRIGGER knowledge_delete_fts AFTER DELETE ON knowledge_items BEGIN
    DELETE FROM knowledge_fts WHERE rowid = OLD.rowid;
END;
