use crate::boards::{exists, require_active_board, touch_board};
use crate::evidence::{item_sources, link_source, EvidenceSpan, ResolvedEvidence};
use crate::store::Store;
use crate::types::{now, CoreError, Result};
use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Idea,
    Plan,
    Decision,
    Task,
    Question,
    Note,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Idea => "idea",
            Self::Plan => "plan",
            Self::Decision => "decision",
            Self::Task => "task",
            Self::Question => "question",
            Self::Note => "note",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    Open,
    InProgress,
    Done,
    Dismissed,
}

impl TaskState {
    fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::InProgress => "in_progress",
            Self::Done => "done",
            Self::Dismissed => "dismissed",
        }
    }
}

#[derive(Debug, Serialize)]
pub struct KnowledgeItem {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub origin: String,
    pub review_state: String,
    pub task_state: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub due_at: Option<i64>,
    pub superseded_by: Option<String>,
    pub position: i64,
}

impl Store {
    pub fn add_manual_item(
        &mut self,
        board: &str,
        kind: Kind,
        title: &str,
        body: &str,
    ) -> Result<String> {
        let title = validate_item(title, body)?;
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        let timestamp = now();
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT INTO knowledge_items(id,kind,title,body,origin,review_state,task_state,created_at,updated_at)
             VALUES(?1,?2,?3,?4,'manual','confirmed',?5,?6,?6)",
            params![id, kind.key(), title, body, (kind == Kind::Task).then_some("open"), timestamp],
        )?;
        link_item(&tx, board, &id)?;
        touch_board(&tx, board, timestamp)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn edit_item(&mut self, board: &str, id: &str, title: &str, body: &str) -> Result<()> {
        let title = validate_item(title, body)?;
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        let timestamp = now();
        exists(tx.execute(
            "UPDATE knowledge_items SET title=?3,body=?4,updated_at=?5 WHERE id=?2
             AND EXISTS(SELECT 1 FROM board_items WHERE board_id=?1 AND item_id=?2)",
            params![board, id, title, body, timestamp],
        )?)?;
        touch_item_boards(&tx, id, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_item_from_board(&mut self, board: &str, item: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        exists(tx.execute(
            "DELETE FROM board_items WHERE board_id=?1 AND item_id=?2",
            params![board, item],
        )?)?;
        tx.execute(
            "DELETE FROM knowledge_items WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM board_items WHERE item_id=?1)",
            [item],
        )?;
        touch_board(&tx, board, now())?;
        tx.commit()?;
        Ok(())
    }

    pub fn review_item(&mut self, board: &str, id: &str, confirm: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        require_item(&tx, board, id)?;
        if confirm {
            let evidence = item_sources(&tx, id)?;
            if evidence.is_empty() || evidence.iter().any(|item| item.quote.is_none()) {
                return Err(CoreError::InvalidInput);
            }
        }
        let timestamp = now();
        let state = if confirm { "confirmed" } else { "rejected" };
        exists(tx.execute(
            "UPDATE knowledge_items SET review_state=?2,
             task_state=CASE WHEN ?2='confirmed' AND kind='task' THEN COALESCE(task_state,'open') ELSE NULL END,
             updated_at=?3 WHERE id=?1 AND origin='extracted'",
            params![id,state,timestamp],
        )?)?;
        touch_item_boards(&tx, id, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn convert_item_to_note(&mut self, board: &str, id: &str) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        require_item(&tx, board, id)?;
        let timestamp = now();
        exists(tx.execute(
            "UPDATE knowledge_items SET origin='manual',kind='note',review_state='confirmed',
             task_state=NULL,due_at=NULL,intent=NULL,extraction_fingerprint=NULL,updated_at=?2
             WHERE id=?1 AND origin='extracted'",
            params![id, timestamp],
        )?)?;
        tx.execute("DELETE FROM knowledge_sources WHERE item_id=?1", [id])?;
        touch_item_boards(&tx, id, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn order_items(&mut self, board: &str, items: &[String]) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        let count: usize = tx.query_row(
            "SELECT count(*) FROM board_items WHERE board_id=?1",
            [board],
            |r| r.get(0),
        )?;
        if items.len() != count || items.iter().collect::<HashSet<_>>().len() != count {
            return Err(CoreError::InvalidInput);
        }
        for (position, id) in items.iter().enumerate() {
            exists(tx.execute(
                "UPDATE board_items SET position=?3 WHERE board_id=?1 AND item_id=?2",
                params![board, id, position],
            )?)?;
        }
        touch_board(&tx, board, now())?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_task_state(
        &mut self,
        board: &str,
        item: &str,
        state: TaskState,
        due: Option<i64>,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        let timestamp = now();
        exists(tx.execute(
            "UPDATE knowledge_items SET task_state=?3,due_at=?4,updated_at=?5
             WHERE id=?2 AND kind='task' AND review_state='confirmed'
             AND EXISTS(SELECT 1 FROM board_items WHERE board_id=?1 AND item_id=?2)",
            params![board, item, state.key(), due, timestamp],
        )?)?;
        touch_item_boards(&tx, item, timestamp)?;
        tx.commit()?;
        Ok(())
    }

    pub fn board_tasks(&self, board: &str, open_only: bool) -> Result<Vec<KnowledgeItem>> {
        let mut query = self.db.prepare_cached(
            "SELECT k.id,k.kind,k.title,k.body,k.origin,k.review_state,k.task_state,k.created_at,
                    k.updated_at,k.due_at,k.superseded_by,b.position
             FROM board_items b JOIN knowledge_items k ON k.id=b.item_id
             WHERE b.board_id=?1 AND k.kind='task' AND k.review_state='confirmed'
               AND (NOT ?2 OR k.task_state='open')
             ORDER BY k.due_at IS NULL,k.due_at,k.created_at,k.id",
        )?;
        let rows = query
            .query_map(params![board, open_only], item_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn add_item_source(&mut self, board: &str, item: &str, span: &EvidenceSpan) -> Result<()> {
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        require_item(&tx, board, item)?;
        link_source(&tx, item, span)?;
        touch_item_boards(&tx, item, now())?;
        tx.commit()?;
        Ok(())
    }

    pub fn board_item_sources(&self, board: &str, item: &str) -> Result<Vec<ResolvedEvidence>> {
        require_item(&self.db, board, item)?;
        item_sources(&self.db, item)
    }

    pub fn board_items(&self, board: &str) -> Result<Vec<KnowledgeItem>> {
        let mut query = self.db.prepare_cached(
            "SELECT k.id,k.kind,k.title,k.body,k.origin,k.review_state,k.task_state,k.created_at,
                    k.updated_at,k.due_at,k.superseded_by,b.position
             FROM board_items b JOIN knowledge_items k ON k.id=b.item_id
             WHERE b.board_id=?1 ORDER BY b.position,k.id",
        )?;
        let rows = query
            .query_map([board], item_from_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

pub(crate) fn require_item(db: &Connection, board: &str, item: &str) -> Result<()> {
    let present: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM board_items WHERE board_id=?1 AND item_id=?2)",
        params![board, item],
        |row| row.get(0),
    )?;
    if !present {
        return Err(CoreError::NotFound);
    }
    Ok(())
}

pub(crate) fn validate_item<'a>(title: &'a str, body: &str) -> Result<&'a str> {
    let title = title.trim();
    if title.is_empty()
        || title.len() > 512
        || body.len() > 65_536
        || title.contains('\0')
        || body.contains('\0')
    {
        return Err(CoreError::InvalidInput);
    }
    Ok(title)
}

pub(crate) fn link_item(db: &Connection, board: &str, item: &str) -> Result<()> {
    db.execute(
        "INSERT INTO board_items(board_id,item_id,position)
         VALUES(?1,?2,(SELECT COALESCE(max(position)+1,0) FROM board_items WHERE board_id=?1))
         ON CONFLICT(board_id,item_id) DO NOTHING",
        params![board, item],
    )?;
    Ok(())
}

pub(crate) fn touch_item_boards(db: &Connection, item: &str, timestamp: i64) -> Result<()> {
    db.execute(
        "UPDATE boards SET updated_at=?2 WHERE id IN (SELECT board_id FROM board_items WHERE item_id=?1)",
        params![item,timestamp],
    )?;
    Ok(())
}

pub(crate) fn item_from_row(row: &Row<'_>) -> rusqlite::Result<KnowledgeItem> {
    Ok(KnowledgeItem {
        id: row.get(0)?,
        kind: row.get(1)?,
        title: row.get(2)?,
        body: row.get(3)?,
        origin: row.get(4)?,
        review_state: row.get(5)?,
        task_state: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
        due_at: row.get(9)?,
        superseded_by: row.get(10)?,
        position: row.get(11)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::TestDirectory;

    #[test]
    fn manual_card_kinds_edit_reorder_and_keep_shared_items() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        let from = store.create_board("Source", "", "blue").unwrap();
        let to = store.create_board("Target", "", "blue").unwrap();
        let kinds = [
            Kind::Idea,
            Kind::Plan,
            Kind::Decision,
            Kind::Task,
            Kind::Question,
            Kind::Note,
        ];
        let mut ids = Vec::new();
        for kind in kinds {
            let id = store
                .add_manual_item(&from, kind, kind.key(), "Old")
                .unwrap();
            store.edit_item(&from, &id, kind.key(), "New").unwrap();
            ids.push(id);
        }
        ids.reverse();
        store.order_items(&from, &ids).unwrap();
        store.merge_boards(&from, &to, true).unwrap();
        store.delete_board(&from).unwrap();
        drop(store);
        let store = Store::open(&dir.db()).unwrap();
        let items = store.board_items(&to).unwrap();
        assert_eq!(
            items.iter().map(|item| &item.id).collect::<Vec<_>>(),
            ids.iter().collect::<Vec<_>>()
        );
        assert_eq!(
            items
                .iter()
                .map(|item| item.kind.as_str())
                .collect::<Vec<_>>(),
            kinds.into_iter().rev().map(Kind::key).collect::<Vec<_>>()
        );
        assert!(items
            .iter()
            .all(|item| item.body == "New" && item.review_state == "confirmed"));
    }

    #[test]
    fn only_confirmed_tasks_enter_open_list_and_completion_persists() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        let board = store.create_board("Plans", "", "blue").unwrap();
        let task = store
            .add_manual_item(&board, Kind::Task, "User-approved", "")
            .unwrap();
        store.db.execute(
            "INSERT INTO knowledge_items(id,kind,title,body,origin,review_state,created_at,updated_at)
             VALUES('fixture-suggested','task','Suggestion','','extracted','suggested',0,0)", [],
        ).unwrap();
        link_item(&store.db, &board, "fixture-suggested").unwrap();
        assert_eq!(store.board_tasks(&board, true).unwrap()[0].id, task);
        assert_eq!(store.board_tasks(&board, true).unwrap().len(), 1);
        assert!(store
            .set_task_state(&board, "fixture-suggested", TaskState::Done, None)
            .is_err());
        store
            .set_task_state(&board, &task, TaskState::Done, Some(1234))
            .unwrap();
        drop(store);
        let store = Store::open(&dir.db()).unwrap();
        assert!(store.board_tasks(&board, true).unwrap().is_empty());
        let tasks = store.board_tasks(&board, false).unwrap();
        assert_eq!(tasks[0].task_state.as_deref(), Some("done"));
        assert_eq!(tasks[0].due_at, Some(1234));
    }

    #[test]
    fn evidence_rejects_unknown_ids_stale_revisions_and_bad_ranges() {
        use crate::conversations::tests::turn;
        use crate::types::Provider;
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Test", "", "blue").unwrap();
        let item = store
            .add_manual_item(&board, Kind::Decision, "Record", "")
            .unwrap();
        let chat = store
            .create_conversation(Provider::Claude, "Fixture", &[turn("a🧪b")])
            .unwrap();
        let message = store.conversation(&chat).unwrap().messages.remove(0);
        let mut span = EvidenceSpan {
            message_id: "unknown".into(),
            revision: 1,
            start_offset: 1,
            end_offset: 2,
        };
        assert!(store.add_item_source(&board, &item, &span).is_err());
        span.message_id = message.id.clone();
        span.revision = 2;
        assert!(store.add_item_source(&board, &item, &span).is_err());
        span.revision = 1;
        span.end_offset = 8;
        assert!(store.add_item_source(&board, &item, &span).is_err());
        span.end_offset = 2;
        store.add_item_source(&board, &item, &span).unwrap();
        let evidence = store.board_item_sources(&board, &item).unwrap();
        assert_eq!(evidence[0].quote.as_deref(), Some("🧪"));
        assert_eq!(evidence[0].conversation_id, chat);
    }
}
