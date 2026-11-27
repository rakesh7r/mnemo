use crate::index_queue::queue_if_final;
use crate::store::Store;
use crate::types::{hash, normalize, now, CaptureMessage, CoreError, Provider, Result, Source};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct Conversation {
    pub id: String,
    pub provider: String,
    pub source_kind: String,
    pub title: String,
    pub source_url: Option<String>,
    pub created_at: Option<i64>,
    pub captured_at: i64,
    pub updated_at: i64,
    pub capture_state: String,
}

#[derive(Debug, Serialize)]
pub struct Message {
    pub id: String,
    pub ordinal: u32,
    pub role: String,
    pub content: String,
    pub revision: u32,
    pub status: String,
    pub created_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct ConversationDetail {
    pub conversation: Conversation,
    pub messages: Vec<Message>,
}

pub(crate) fn insert_conversation(
    db: &Connection,
    provider: Provider,
    source: Source,
    source_key: Option<&str>,
    title: &str,
    url: Option<&str>,
    created_at: Option<i64>,
    captured_at: i64,
    capture_state: &str,
) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO conversations
         (id, provider, source_kind, source_key, title, source_url, created_at,
          captured_at, updated_at, capture_state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9)",
        params![
            id,
            provider.key(),
            source.key(),
            source_key,
            title,
            url,
            created_at,
            captured_at,
            capture_state
        ],
    )?;
    Ok(id)
}

pub(crate) fn insert_message(
    db: &Connection,
    conversation_id: &str,
    ordinal: u32,
    message: &CaptureMessage,
    captured_at: i64,
) -> Result<String> {
    let id = Uuid::new_v4().to_string();
    db.execute(
        "INSERT INTO messages
         (id, conversation_id, source_message_key, ordinal, role, content, content_hash,
          revision, status, created_at, captured_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, ?10)",
        params![
            id,
            conversation_id,
            message.source_message_key,
            ordinal,
            message.role.key(),
            message.text,
            hash(&normalize(&message.text)),
            message.status.key(),
            message.created_at,
            captured_at
        ],
    )?;
    queue_if_final(db, &id)?;
    Ok(id)
}

pub(crate) fn update_message(
    db: &Connection,
    id: &str,
    message: &CaptureMessage,
    updated_at: i64,
) -> Result<()> {
    let changed = db.execute(
        "UPDATE messages
         SET revision = revision + (content != ?2 OR role != ?3),
             content = ?2, role = ?3, content_hash = ?4, status = ?5,
             created_at = COALESCE(created_at, ?6), updated_at = ?7
         WHERE id = ?1",
        params![
            id,
            message.text,
            message.role.key(),
            hash(&normalize(&message.text)),
            message.status.key(),
            message.created_at,
            updated_at
        ],
    )?;
    if changed == 0 {
        return Err(CoreError::NotFound);
    }
    queue_if_final(db, id)?;
    Ok(())
}

impl Store {
    pub fn create_conversation(
        &mut self,
        provider: Provider,
        title: &str,
        turns: &[CaptureMessage],
    ) -> Result<String> {
        let tx = self.db.transaction()?;
        let timestamp = now();
        let id = insert_conversation(
            &tx,
            provider,
            Source::Manual,
            None,
            title,
            None,
            None,
            timestamp,
            "full",
        )?;
        for (ordinal, turn) in turns.iter().enumerate() {
            insert_message(&tx, &id, ordinal as u32, turn, timestamp)?;
        }
        tx.commit()?;
        Ok(id)
    }

    pub fn edit_message(&mut self, id: &str, message: &CaptureMessage) -> Result<()> {
        let tx = self.db.transaction()?;
        let timestamp = now();
        update_message(&tx, id, message, timestamp)?;
        tx.execute(
            "UPDATE conversations SET updated_at = ?2
             WHERE id = (SELECT conversation_id FROM messages WHERE id = ?1)",
            params![id, timestamp],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn conversation(&self, id: &str) -> Result<ConversationDetail> {
        let conversation = self
            .db
            .query_row(
                "SELECT id, provider, source_kind, title, source_url, created_at,
                    captured_at, updated_at, capture_state FROM conversations WHERE id = ?1",
                [id],
                |row| {
                    Ok(Conversation {
                        id: row.get(0)?,
                        provider: row.get(1)?,
                        source_kind: row.get(2)?,
                        title: row.get(3)?,
                        source_url: row.get(4)?,
                        created_at: row.get(5)?,
                        captured_at: row.get(6)?,
                        updated_at: row.get(7)?,
                        capture_state: row.get(8)?,
                    })
                },
            )
            .optional()?
            .ok_or(CoreError::NotFound)?;
        let mut query = self.db.prepare(
            "SELECT id, ordinal, role, content, revision, status, created_at
             FROM messages WHERE conversation_id = ?1 ORDER BY ordinal, id",
        )?;
        let messages = query
            .query_map([id], |row| {
                Ok(Message {
                    id: row.get(0)?,
                    ordinal: row.get(1)?,
                    role: row.get(2)?,
                    content: row.get(3)?,
                    revision: row.get(4)?,
                    status: row.get(5)?,
                    created_at: row.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(ConversationDetail {
            conversation,
            messages,
        })
    }

    pub fn delete_conversation(&mut self, id: &str) -> Result<()> {
        if self
            .db
            .execute("DELETE FROM conversations WHERE id = ?1", [id])?
            == 0
        {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::types::{MessageStatus, Role};

    pub fn turn(text: &str) -> CaptureMessage {
        CaptureMessage {
            source_message_key: None,
            ordinal: None,
            role: Role::User,
            text: text.to_owned(),
            status: MessageStatus::Final,
            created_at: None,
        }
    }

    #[test]
    fn conversation_lifecycle_preserves_raw_text_and_cascades() {
        let mut store = Store::memory().unwrap();
        let original = "e\u{0301}\r\n```rust\r\nlet x = 1;\r\n```";
        let id = store
            .create_conversation(Provider::Claude, "Fixture", &[turn(original)])
            .unwrap();
        let detail = store.conversation(&id).unwrap();
        assert_eq!(detail.messages[0].content, original);
        let message_id = &detail.messages[0].id;
        store.edit_message(message_id, &turn("Edited")).unwrap();
        let detail = store.conversation(&id).unwrap();
        assert_eq!(detail.messages[0].content, "Edited");
        assert_eq!(detail.messages[0].revision, 2);
        assert_eq!(&detail.messages[0].id, message_id);
        store.delete_conversation(&id).unwrap();
        assert!(matches!(store.conversation(&id), Err(CoreError::NotFound)));
        assert_eq!(
            store
                .db
                .query_row("SELECT count(*) FROM messages", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
