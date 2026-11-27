CREATE VIRTUAL TABLE chunk_fts USING fts5(text, title, tokenize = 'unicode61');
CREATE INDEX chunks_by_message ON chunks(message_id);

CREATE TRIGGER chunks_delete_fts AFTER DELETE ON chunks BEGIN
    DELETE FROM chunk_fts WHERE rowid = OLD.rowid;
END;

CREATE TRIGGER messages_invalidate_chunks AFTER UPDATE OF revision, status ON messages
WHEN OLD.revision != NEW.revision OR NEW.status != 'final' BEGIN
    DELETE FROM chunks WHERE message_id = NEW.id;
END;

CREATE TRIGGER conversations_retitle_fts AFTER UPDATE OF title ON conversations
WHEN OLD.title IS NOT NEW.title BEGIN
    UPDATE chunk_fts SET title = NEW.title WHERE rowid IN (
        SELECT ch.rowid FROM chunks ch JOIN messages m ON m.id = ch.message_id
        WHERE m.conversation_id = NEW.id
    );
END;
