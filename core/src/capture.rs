use crate::conversations::insert_conversation;
use crate::store::Store;
use crate::types::{now, CaptureSnapshot, Completeness, CoreError, Provider, Result, Source};
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::HashSet;

pub const MAX_CAPTURE_BYTES: usize = 8 * 1024 * 1024;

pub fn decode_capture(payload: &[u8]) -> Result<CaptureSnapshot> {
    if payload.len() > MAX_CAPTURE_BYTES {
        return Err(CoreError::InvalidInput);
    }
    let mut snapshot: CaptureSnapshot =
        serde_json::from_slice(payload).map_err(|_| CoreError::InvalidInput)?;
    if snapshot.schema_version != 1
        || !identity(&snapshot.session_key)
        || snapshot
            .source_key
            .as_deref()
            .is_some_and(|key| !identity(key))
        || snapshot
            .title
            .as_ref()
            .is_some_and(|title| title.len() > 4096 || title.contains('\0'))
        || snapshot.observed_at < 0
        || snapshot.messages.is_empty()
        || snapshot.messages.len() > 10_000
        || (snapshot.provider == Provider::Unknown
            && matches!(snapshot.source_kind, Source::Native | Source::Browser))
    {
        return Err(CoreError::InvalidInput);
    }
    if let Some(url) = &snapshot.source_url {
        snapshot.source_url = Some(
            snapshot
                .provider
                .safe_url(url)
                .ok_or(CoreError::InvalidInput)?,
        );
    }
    let mut keys = HashSet::new();
    let mut ordinals = HashSet::new();
    for message in &snapshot.messages {
        if message
            .source_message_key
            .as_deref()
            .is_some_and(|key| !identity(key) || !keys.insert(key))
            || message
                .ordinal
                .is_some_and(|ordinal| !ordinals.insert(ordinal))
            || message.text.trim().is_empty()
            || message.text.contains('\0')
        {
            return Err(CoreError::InvalidInput);
        }
    }
    Ok(snapshot)
}

fn identity(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 512
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte))
}

impl Store {
    pub fn ingest_snapshot(&mut self, payload: &[u8]) -> Result<String> {
        let event = decode_capture(payload)?;
        let tx = self.db.transaction()?;
        let timestamp = now();
        let id = conversation_id(&tx, &event, timestamp)?;
        let detail = {
            let mut query = tx.prepare(
                "SELECT id, source_message_key, ordinal, role, content FROM messages
                 WHERE conversation_id = ?1 ORDER BY ordinal, id",
            )?;
            let rows = query
                .query_map([&id], |row| {
                    Ok(StoredTurn {
                        id: row.get(0)?,
                        key: row.get(1)?,
                        ordinal: row.get(2)?,
                        role: row.get(3)?,
                        content: row.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        let mut next_ordinal = detail
            .last()
            .map_or(0, |turn| turn.ordinal.saturating_add(1));
        for (index, message) in event.messages.iter().enumerate() {
            let ordinal = message.ordinal.unwrap_or(index as u32);
            let existing = detail
                .iter()
                .find(|turn| match &message.source_message_key {
                    Some(key) => turn.key.as_ref() == Some(key),
                    None => {
                        event.completeness == Completeness::Full
                            && turn.key.is_none()
                            && turn.ordinal == ordinal
                            && turn.role == message.role.key()
                            && turn.content == message.text
                    }
                });
            if let Some(turn) = existing {
                debug_assert!(!turn.id.is_empty());
                continue;
            }
            let ordinal = if detail.is_empty() {
                ordinal
            } else {
                next_ordinal
            };
            crate::conversations::insert_message(&tx, &id, ordinal, message, timestamp)?;
            next_ordinal = next_ordinal.saturating_add(1);
        }
        tx.commit()?;
        Ok(id)
    }
}

struct StoredTurn {
    id: String,
    key: Option<String>,
    ordinal: u32,
    role: String,
    content: String,
}

fn conversation_id(db: &Connection, event: &CaptureSnapshot, timestamp: i64) -> Result<String> {
    let provider = event.provider.key();
    let source = event.source_kind.key();
    let stable: Option<String> = match &event.source_key {
        Some(key) => db.query_row(
            "SELECT id FROM conversations WHERE provider = ?1 AND source_kind = ?2 AND source_key = ?3",
            params![provider, source, key], |row| row.get(0),
        ).optional()?,
        None => None,
    };
    let alias: Option<(String, Option<String>)> = db.query_row(
        "SELECT c.id, c.source_key FROM capture_aliases a JOIN conversations c ON c.id = a.conversation_id
         WHERE a.provider = ?1 AND a.source_kind = ?2 AND a.session_key = ?3",
        params![provider, source, event.session_key],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional()?;
    let id = match (stable, alias) {
        (Some(id), _) => id,
        (None, Some((id, previous_key)))
            if event.source_key.is_none() || previous_key == event.source_key =>
        {
            id
        }
        _ => insert_conversation(
            db,
            event.provider,
            event.source_kind,
            event.source_key.as_deref(),
            event.title.as_deref().unwrap_or("Untitled conversation"),
            event.source_url.as_deref(),
            None,
            timestamp,
            event.completeness.key(),
        )?,
    };
    db.execute(
        "INSERT INTO capture_aliases (provider, source_kind, session_key, conversation_id)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(provider, source_kind, session_key) DO UPDATE SET conversation_id=excluded.conversation_id",
        params![provider, source, event.session_key, id],
    )?;
    Ok(id)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::types::Completeness;

    pub fn snapshot() -> CaptureSnapshot {
        CaptureSnapshot {
            schema_version: 1,
            provider: Provider::Chatgpt,
            source_kind: Source::Browser,
            source_key: Some("fixture-conversation".into()),
            session_key: "fixture-session".into(),
            title: None,
            source_url: Some("https://chatgpt.com/c/fixture-conversation".into()),
            observed_at: 1,
            completeness: Completeness::Full,
            messages: vec![turn("Fixture")],
        }
    }

    #[test]
    fn capture_boundary_rejects_invalid_payloads_and_cleans_urls() {
        assert!(decode_capture(&vec![0; MAX_CAPTURE_BYTES + 1]).is_err());
        assert!(decode_capture(b"{ malformed").is_err());
        let mut event = snapshot();
        for url in [
            "http://chatgpt.com/c/test",
            "https://chatgpt.com.example/c/test",
            "https://chatgpt.com@other.example/c/test",
            "https://chatgpt.com/c/one/two",
            "https://claude.ai/chat/test",
        ] {
            event.source_url = Some(url.into());
            assert!(decode_capture(&serde_json::to_vec(&event).unwrap()).is_err());
        }
        event.source_url = Some("https://chatgpt.com/c/test?value=fixture#fragment".into());
        let parsed = decode_capture(&serde_json::to_vec(&event).unwrap()).unwrap();
        assert_eq!(
            parsed.source_url.as_deref(),
            Some("https://chatgpt.com/c/test")
        );
        event.schema_version = 2;
        assert!(decode_capture(&serde_json::to_vec(&event).unwrap()).is_err());
    }

    #[test]
    fn replay_preserves_repeated_turns_and_keeps_provider_identities_separate() {
        let mut store = Store::memory().unwrap();
        let mut event = snapshot();
        event.messages.push(turn("Fixture"));
        let bytes = serde_json::to_vec(&event).unwrap();
        let id = store.ingest_snapshot(&bytes).unwrap();
        for _ in 0..10 {
            assert_eq!(store.ingest_snapshot(&bytes).unwrap(), id);
        }
        let detail = store.conversation(&id).unwrap();
        assert_eq!(detail.messages.len(), 2);
        assert_ne!(detail.messages[0].id, detail.messages[1].id);
        event.provider = Provider::Claude;
        event.source_url = None;
        assert_ne!(
            store
                .ingest_snapshot(&serde_json::to_vec(&event).unwrap())
                .unwrap(),
            id
        );
    }
}
