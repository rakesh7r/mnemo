CREATE TABLE knowledge_items_new (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('idea','plan','decision','task','question','note')),
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    origin TEXT NOT NULL CHECK(origin IN ('manual','extracted')),
    review_state TEXT NOT NULL CHECK(review_state IN ('suggested','confirmed','rejected','stale')),
    task_state TEXT CHECK(task_state IS NULL OR (
        task_state IN ('open','in_progress','done','dismissed') AND kind = 'task' AND review_state = 'confirmed'
    )),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    due_at INTEGER,
    superseded_by TEXT REFERENCES knowledge_items_new(id) ON DELETE SET NULL
);
INSERT INTO knowledge_items_new SELECT * FROM knowledge_items;

CREATE TABLE knowledge_sources_new (
    item_id TEXT NOT NULL REFERENCES knowledge_items_new(id) ON DELETE CASCADE,
    message_id TEXT NOT NULL REFERENCES messages(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    start_offset INTEGER NOT NULL,
    end_offset INTEGER NOT NULL CHECK(end_offset > start_offset AND start_offset >= 0),
    PRIMARY KEY(item_id,message_id,revision,start_offset,end_offset)
);
INSERT INTO knowledge_sources_new SELECT * FROM knowledge_sources;
CREATE TABLE board_items_new (
    board_id TEXT NOT NULL REFERENCES boards(id) ON DELETE CASCADE,
    item_id TEXT NOT NULL REFERENCES knowledge_items_new(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    PRIMARY KEY(board_id,item_id)
);
INSERT INTO board_items_new SELECT * FROM board_items;

DROP TABLE knowledge_sources;
DROP TABLE board_items;
DROP TABLE knowledge_items;
ALTER TABLE knowledge_items_new RENAME TO knowledge_items;
ALTER TABLE board_items_new RENAME TO board_items;
ALTER TABLE knowledge_sources_new RENAME TO knowledge_sources;
CREATE INDEX knowledge_sources_by_message ON knowledge_sources(message_id);
CREATE INDEX board_items_position ON board_items(board_id, position, item_id);
CREATE INDEX board_items_by_item ON board_items(item_id);
DELETE FROM knowledge_fts;
INSERT INTO knowledge_fts(rowid,title,body)
SELECT rowid,title,body FROM knowledge_items WHERE review_state='confirmed';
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
