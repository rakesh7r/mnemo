use crate::evidence::{resolve, EvidenceSpan};
use crate::store::Store;
use crate::types::{now, CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct Board {
    pub id: String,
    pub title: String,
    pub description: String,
    pub color: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub archived_at: Option<i64>,
}

#[derive(Serialize)]
pub struct BoardPin {
    pub id: String,
    pub span: EvidenceSpan,
    pub conversation_id: String,
    pub text: Option<String>,
    pub stale: bool,
    pub position: i64,
}

impl Store {
    pub fn create_board(&mut self, title: &str, description: &str, color: &str) -> Result<String> {
        create_board_on(&self.db, title, description, color, now())
    }

    pub fn edit_board(
        &mut self,
        id: &str,
        title: &str,
        description: &str,
        color: &str,
    ) -> Result<()> {
        let title = validate_board(title, description, color)?;
        let changed = self.db.execute(
            "UPDATE boards SET title=?2, description=?3, color=?4, updated_at=?5 WHERE id=?1",
            params![id, title, description, color, now()],
        )?;
        exists(changed)
    }

    pub fn archive_board(&mut self, id: &str, archive: bool) -> Result<()> {
        let timestamp = now();
        let archived = archive.then_some(timestamp);
        exists(self.db.execute(
            "UPDATE boards SET archived_at=?2, updated_at=?3 WHERE id=?1",
            params![id, archived, timestamp],
        )?)
    }

    pub fn delete_board(&mut self, id: &str) -> Result<()> {
        exists(self.db.execute("DELETE FROM boards WHERE id=?1", [id])?)
    }

    pub fn merge_boards(&mut self, source: &str, target: &str, confirmed: bool) -> Result<()> {
        if !confirmed || source == target {
            return Err(CoreError::InvalidInput);
        }
        let tx = self.db.transaction()?;
        require_active_board(&tx, source)?;
        require_active_board(&tx, target)?;
        tx.execute(
            "INSERT INTO board_conversations(board_id,conversation_id,added_at,origin)
             SELECT ?2,conversation_id,added_at,origin FROM board_conversations WHERE board_id=?1
             ON CONFLICT(board_id,conversation_id) DO NOTHING",
            params![source, target],
        )?;
        let pin_offset: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position)+1,0) FROM board_pins WHERE board_id=?1",
            [target],
            |row| row.get(0),
        )?;
        tx.execute(
            "UPDATE board_pins SET board_id=?2, position=position+?3 WHERE board_id=?1",
            params![source, target, pin_offset],
        )?;
        let item_offset: i64 = tx.query_row(
            "SELECT COALESCE(MAX(position)+1,0) FROM board_items WHERE board_id=?1",
            [target],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO board_items(board_id,item_id,position)
             SELECT ?2,item_id,position+?3 FROM board_items WHERE board_id=?1
             ON CONFLICT(board_id,item_id) DO NOTHING",
            params![source, target, item_offset],
        )?;
        tx.execute(
            "DELETE FROM board_summaries WHERE board_id IN (?1,?2)",
            params![source, target],
        )?;
        let timestamp = now();
        tx.execute(
            "UPDATE boards SET archived_at=?2, updated_at=?2 WHERE id=?1",
            params![source, timestamp],
        )?;
        touch_board(&tx, target, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn board(&self, id: &str) -> Result<Board> {
        self.db.query_row(
            "SELECT id,title,description,color,created_at,updated_at,archived_at FROM boards WHERE id=?1",
            [id], board_from_row,
        ).optional()?.ok_or(CoreError::NotFound)
    }

    pub fn set_board_membership(
        &mut self,
        board: &str,
        conversation: &str,
        included: bool,
    ) -> Result<()> {
        let timestamp = now();
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        if included {
            link_conversation_on(&tx, board, conversation, "manual", timestamp)?;
        } else {
            tx.execute(
                "DELETE FROM board_conversations WHERE board_id=?1 AND conversation_id=?2",
                params![board, conversation],
            )?;
        }
        touch_board(&tx, board, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn board_conversations(
        &self,
        board: &str,
    ) -> Result<Vec<crate::conversations::Conversation>> {
        let mut query = self.db.prepare_cached(
            "SELECT c.id,c.provider,c.source_kind,c.title,c.source_url,c.created_at,c.captured_at,
                    c.updated_at,c.capture_state
             FROM board_conversations b JOIN conversations c ON c.id=b.conversation_id
             WHERE b.board_id=?1 ORDER BY b.added_at DESC,c.id",
        )?;
        let rows = query
            .query_map([board], crate::conversations::conversation_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn pin_excerpt(&mut self, board: &str, span: &EvidenceSpan) -> Result<String> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        resolve(&tx, span)?;
        let id = Uuid::new_v4().to_string();
        let timestamp = now();
        tx.execute(
            "INSERT INTO board_pins(id,board_id,message_id,revision,start_offset,end_offset,position,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,(SELECT COALESCE(max(position)+1,0) FROM board_pins WHERE board_id=?2),?7)",
            params![id,board,span.message_id,span.revision,span.start_offset,span.end_offset,timestamp],
        )?;
        touch_board(&tx, board, timestamp)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn unpin_excerpt(&mut self, board: &str, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        exists(tx.execute(
            "DELETE FROM board_pins WHERE board_id=?1 AND id=?2",
            params![board, id],
        )?)?;
        touch_board(&tx, board, now())?;
        tx.commit()?;
        Ok(())
    }

    pub fn board_pins(&self, board: &str) -> Result<Vec<BoardPin>> {
        let mut query = self.db.prepare_cached(
            "SELECT p.id,p.message_id,p.revision,p.start_offset,p.end_offset,p.position,m.conversation_id
             FROM board_pins p JOIN messages m ON m.id=p.message_id
             WHERE p.board_id=?1 ORDER BY p.position,p.id",
        )?;
        let rows = query
            .query_map([board], |row| {
                Ok((
                    row.get(0)?,
                    EvidenceSpan {
                        message_id: row.get(1)?,
                        revision: row.get(2)?,
                        start_offset: row.get(3)?,
                        end_offset: row.get(4)?,
                    },
                    row.get(5)?,
                    row.get(6)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(id, span, position, conversation_id)| {
                let text = match resolve(&self.db, &span) {
                    Ok(text) => Some(text),
                    Err(CoreError::InvalidInput | CoreError::NotFound) => None,
                    Err(error) => return Err(error),
                };
                Ok(BoardPin {
                    id,
                    stale: text.is_none(),
                    text,
                    span,
                    conversation_id,
                    position,
                })
            })
            .collect()
    }

    pub fn list_boards(&self, archived: bool) -> Result<Vec<Board>> {
        let mut query = self.db.prepare_cached(
            "SELECT id,title,description,color,created_at,updated_at,archived_at FROM boards
             WHERE (archived_at IS NOT NULL) = ?1 ORDER BY updated_at DESC,id",
        )?;
        let boards = query
            .query_map([archived], board_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(boards)
    }
}

pub(crate) fn create_board_on(
    db: &Connection,
    title: &str,
    description: &str,
    color: &str,
    timestamp: i64,
) -> Result<String> {
    let title = validate_board(title, description, color)?;
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO boards(id,title,description,color,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?5)",
        params![id, title, description, color, timestamp],
    )?;
    Ok(id)
}

fn validate_board<'a>(title: &'a str, description: &str, color: &str) -> Result<&'a str> {
    let title = title.trim();
    if title.is_empty()
        || title.len() > 512
        || description.len() > 16_384
        || color.is_empty()
        || color.len() > 32
        || !color
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        || title.contains('\0')
        || description.contains('\0')
    {
        return Err(CoreError::InvalidInput);
    }
    Ok(title)
}

fn board_from_row(row: &Row<'_>) -> rusqlite::Result<Board> {
    Ok(Board {
        id: row.get(0)?,
        title: row.get(1)?,
        description: row.get(2)?,
        color: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        archived_at: row.get(6)?,
    })
}

pub(crate) fn exists(changed: usize) -> Result<()> {
    if changed == 0 {
        Err(CoreError::NotFound)
    } else {
        Ok(())
    }
}

pub(crate) fn require_active_board(db: &Connection, id: &str) -> Result<()> {
    let active: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM boards WHERE id=?1 AND archived_at IS NULL)",
        [id],
        |row| row.get(0),
    )?;
    if !active {
        return Err(CoreError::NotFound);
    }
    Ok(())
}

pub(crate) fn touch_board(db: &Connection, board: &str, timestamp: i64) -> Result<()> {
    exists(db.execute(
        "UPDATE boards SET updated_at=?2 WHERE id=?1",
        params![board, timestamp],
    )?)
}

pub(crate) fn link_conversation_on(
    db: &Connection,
    board: &str,
    conversation: &str,
    origin: &str,
    added_at: i64,
) -> Result<()> {
    let exists: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",
        [conversation],
        |row| row.get(0),
    )?;
    if !exists {
        return Err(CoreError::NotFound);
    }
    db.execute(
        "INSERT INTO board_conversations(board_id,conversation_id,added_at,origin)
         VALUES(?1,?2,?3,?4) ON CONFLICT(board_id,conversation_id) DO NOTHING",
        params![board, conversation, added_at, origin],
    )?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::tests::TestDirectory;

    #[test]
    fn boards_persist_rename_archive_and_restore() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        assert!(store.create_board(" ", "", "blue").is_err());
        let id = store
            .create_board("Build Plan", "Plan details", "blue")
            .unwrap();
        store
            .edit_board(&id, "Release Plan", "Revised details", "green")
            .unwrap();
        store.archive_board(&id, true).unwrap();
        assert!(store.list_boards(false).unwrap().is_empty());
        drop(store);

        let mut store = Store::open(&dir.db()).unwrap();
        let archived = store.list_boards(true).unwrap();
        assert_eq!(
            (
                &archived[0].id,
                archived[0].title.as_str(),
                archived[0].description.as_str()
            ),
            (&id, "Release Plan", "Revised details")
        );
        store.archive_board(&id, false).unwrap();
        assert_eq!(store.list_boards(false).unwrap()[0].color, "green");
        assert!(store.board(&id).unwrap().archived_at.is_none());
    }

    #[test]
    fn membership_is_independent_of_original_conversation() {
        use crate::conversations::tests::turn;
        use crate::types::Provider;
        let mut store = Store::memory().unwrap();
        let id = store
            .create_conversation(Provider::Gemini, "Fixture", &[turn("Same source")])
            .unwrap();
        let first = store.create_board("First", "", "blue").unwrap();
        let second = store.create_board("Second", "", "blue").unwrap();
        for board in [&first, &second, &first] {
            store.set_board_membership(board, &id, true).unwrap();
        }
        assert_eq!(store.board_conversations(&first).unwrap().len(), 1);
        assert_eq!(store.board_conversations(&second).unwrap()[0].id, id);
        store.set_board_membership(&first, &id, false).unwrap();
        assert!(store.board_conversations(&first).unwrap().is_empty());
        assert_eq!(
            store.conversation(&id).unwrap().messages[0].content,
            "Same source"
        );
    }

    #[test]
    fn excerpt_uses_unicode_scalar_offsets_and_marks_revisions_stale() {
        use crate::conversations::tests::turn;
        use crate::types::Provider;
        let mut store = Store::memory().unwrap();
        let id = store
            .create_conversation(Provider::Gemini, "Fixture", &[turn("x🧪e\u{301}z")])
            .unwrap();
        let message = store.conversation(&id).unwrap().messages.remove(0);
        let board = store.create_board("Test", "", "blue").unwrap();
        let span = EvidenceSpan {
            message_id: message.id.clone(),
            revision: 1,
            start_offset: 1,
            end_offset: 4,
        };
        let pin = store.pin_excerpt(&board, &span).unwrap();
        let pins = store.board_pins(&board).unwrap();
        assert_eq!(pins[0].id, pin);
        assert_eq!(pins[0].text.as_deref(), Some("🧪e\u{301}"));
        store
            .edit_message(&message.id, &turn("New revision"))
            .unwrap();
        let pins = store.board_pins(&board).unwrap();
        assert!(pins[0].stale);
        assert!(pins[0].text.is_none());
        assert!(store.pin_excerpt(&board, &span).is_err());
        store.unpin_excerpt(&board, &pin).unwrap();
        assert!(store.board_pins(&board).unwrap().is_empty());
    }

    #[test]
    fn merge_unions_memberships_preserves_pin_ids_and_delete_keeps_chats() {
        use crate::conversations::tests::turn;
        use crate::types::Provider;
        let mut store = Store::memory().unwrap();
        let source = store.create_board("Source", "", "blue").unwrap();
        let target = store.create_board("Target", "", "blue").unwrap();
        let first = store
            .create_conversation(Provider::Chatgpt, "Fixture", &[turn("one")])
            .unwrap();
        let second = store
            .create_conversation(Provider::Claude, "Fixture", &[turn("two")])
            .unwrap();
        store.set_board_membership(&source, &first, true).unwrap();
        store.set_board_membership(&target, &second, true).unwrap();
        store.set_board_membership(&target, &first, true).unwrap();
        let message_id = store.conversation(&first).unwrap().messages.remove(0).id;
        let pin = store
            .pin_excerpt(
                &source,
                &EvidenceSpan {
                    message_id,
                    revision: 1,
                    start_offset: 0,
                    end_offset: 3,
                },
            )
            .unwrap();
        assert!(store.merge_boards(&source, &target, false).is_err());
        store.merge_boards(&source, &target, true).unwrap();
        assert_eq!(store.board_conversations(&target).unwrap().len(), 2);
        assert_eq!(store.board_pins(&target).unwrap()[0].id, pin);
        assert!(store.board(&source).unwrap().archived_at.is_some());
        store.delete_board(&target).unwrap();
        assert!(store.board(&target).is_err());
        assert_eq!(
            store.conversation(&first).unwrap().messages[0].content,
            "one"
        );
        assert_eq!(
            store.conversation(&second).unwrap().messages[0].content,
            "two"
        );
    }
}
