CREATE TRIGGER messages_remove_workspace_derivatives BEFORE DELETE ON messages BEGIN
    DELETE FROM knowledge_items WHERE origin='extracted'
      AND id IN (SELECT item_id FROM knowledge_sources WHERE message_id=OLD.id);
    DELETE FROM board_summaries WHERE board_id IN
      (SELECT board_id FROM summary_sources WHERE message_id=OLD.id);
END;

CREATE TRIGGER messages_stale_workspace_derivatives AFTER UPDATE OF revision,status ON messages
WHEN NEW.revision != OLD.revision OR (OLD.status='final' AND NEW.status!='final') BEGIN
    UPDATE knowledge_items SET review_state='stale', task_state=NULL
      WHERE origin='extracted' AND review_state IN ('suggested','confirmed')
        AND id IN (SELECT item_id FROM knowledge_sources WHERE message_id=NEW.id);
    DELETE FROM board_summaries WHERE board_id IN
      (SELECT board_id FROM summary_sources WHERE message_id=NEW.id);
    UPDATE extraction_jobs SET state='cancelled' WHERE message_id=NEW.id
      AND (revision!=NEW.revision OR NEW.status!='final') AND state IN ('running','pending');
END;

CREATE TRIGGER conversations_remove_suggestions BEFORE DELETE ON conversations BEGIN
    DELETE FROM board_suggestions WHERE id IN
      (SELECT suggestion_id FROM suggestion_members WHERE conversation_id=OLD.id);
END;

CREATE TRIGGER memberships_remove_summary AFTER DELETE ON board_conversations BEGIN
    DELETE FROM board_summaries WHERE board_id=OLD.board_id AND EXISTS (
      SELECT 1 FROM summary_sources ss JOIN messages m ON m.id=ss.message_id
      WHERE ss.board_id=OLD.board_id AND m.conversation_id=OLD.conversation_id
    );
END;
