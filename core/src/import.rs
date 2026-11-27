use crate::store::Store;
use crate::types::{
    hash, normalize, now, CaptureMessage, CaptureSnapshot, Completeness, CoreError, MessageStatus,
    Provider, Result, Role, Source,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const MAX_IMPORT_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NormalizedImport {
    schema_version: u32,
    conversations: Vec<ImportedConversation>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportedConversation {
    pub provider: Provider,
    pub source_key: Option<String>,
    pub title: Option<String>,
    pub created_at: Option<i64>,
    pub messages: Vec<ImportedMessage>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImportedMessage {
    pub source_message_key: Option<String>,
    pub role: Role,
    pub content: String,
    pub created_at: Option<i64>,
}

#[derive(Serialize)]
pub struct ImportPreview {
    pub fingerprint: String,
    pub conversations: usize,
    pub messages: usize,
    pub skipped: usize,
}

pub struct ImportPlan {
    conversations: Vec<CaptureSnapshot>,
    original_times: Vec<Option<i64>>,
    preview: ImportPreview,
}

impl ImportPlan {
    pub fn read(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(|_| CoreError::InvalidInput)?;
        let metadata = file.metadata().map_err(|_| CoreError::InvalidInput)?;
        if !metadata.is_file() || metadata.len() > MAX_IMPORT_BYTES {
            return Err(CoreError::InvalidInput);
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_IMPORT_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| CoreError::InvalidInput)?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.is_empty() || bytes.len() as u64 > MAX_IMPORT_BYTES {
            return Err(CoreError::InvalidInput);
        }
        if bytes
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            == Some(b'[')
        {
            return crate::chatgpt_export::parse(bytes);
        }
        let import: NormalizedImport =
            serde_json::from_slice(bytes).map_err(|_| CoreError::InvalidInput)?;
        if import.schema_version != 1 {
            return Err(CoreError::InvalidInput);
        }
        Self::prepare(import.conversations, "normalized", 0, bytes)
    }

    pub(crate) fn prepare(
        conversations: Vec<ImportedConversation>,
        format: &str,
        skipped: usize,
        bytes: &[u8],
    ) -> Result<Self> {
        let mut prepared = Vec::with_capacity(conversations.len());
        let mut original_times = Vec::with_capacity(conversations.len());
        let timestamp = now();
        let mut count = 0;
        for item in conversations {
            let key = match item.source_key.as_deref() {
                Some(key) if !key.trim().is_empty() && key.len() <= 4096 => hash(key),
                Some(_) => return Err(CoreError::InvalidInput),
                None => {
                    let turns: Vec<_> = item
                        .messages
                        .iter()
                        .map(|turn| (turn.role, normalize(&turn.content), turn.created_at))
                        .collect();
                    let identity =
                        serde_json::to_string(&(item.title.as_deref(), item.created_at, turns))
                            .map_err(|_| CoreError::InvalidInput)?;
                    hash(&identity)
                }
            };
            let source_key = format!("{format}:{key}");
            let snapshot = CaptureSnapshot {
                schema_version: 1,
                provider: item.provider,
                source_kind: Source::Import,
                source_key: Some(source_key.clone()),
                session_key: source_key,
                title: item.title,
                source_url: None,
                observed_at: timestamp,
                completeness: Completeness::Full,
                messages: item
                    .messages
                    .into_iter()
                    .enumerate()
                    .map(|(index, turn)| CaptureMessage {
                        source_message_key: Some(match turn.source_message_key {
                            Some(key) => format!("source:{}", hash(&key)),
                            None => format!("position:{index}"),
                        }),
                        ordinal: None,
                        role: turn.role,
                        text: turn.content,
                        status: MessageStatus::Final,
                        created_at: turn.created_at,
                    })
                    .collect(),
            };
            let encoded = serde_json::to_vec(&snapshot).map_err(|_| CoreError::InvalidInput)?;
            prepared.push(crate::capture::decode_capture(&encoded)?);
            original_times.push(item.created_at);
            count += snapshot.messages.len();
        }
        Ok(Self {
            preview: ImportPreview {
                fingerprint: format!("{:x}", Sha256::digest(bytes)),
                conversations: prepared.len(),
                messages: count,
                skipped,
            },
            conversations: prepared,
            original_times,
        })
    }

    pub fn preview(&self) -> &ImportPreview {
        &self.preview
    }

    pub fn commit(self, store: &mut Store, fingerprint: &str, cancel: &AtomicBool) -> Result<u32> {
        if fingerprint != self.preview.fingerprint {
            return Err(CoreError::InvalidInput);
        }
        let tx = store.db.transaction()?;
        for (snapshot, original_time) in self.conversations.into_iter().zip(self.original_times) {
            if cancel.load(Ordering::Acquire) {
                return Err(CoreError::Cancelled);
            }
            let id = crate::capture::reconcile_on(&tx, snapshot)?;
            tx.execute(
                "UPDATE conversations SET created_at = COALESCE(created_at, ?2) WHERE id = ?1",
                rusqlite::params![id, original_time],
            )?;
        }
        if cancel.load(Ordering::Acquire) {
            return Err(CoreError::Cancelled);
        }
        tx.commit()?;
        self.preview
            .conversations
            .try_into()
            .map_err(|_| CoreError::InvalidInput)
    }
}

impl Store {
    pub fn paste_conversation(
        &mut self,
        provider: Provider,
        title: String,
        user: String,
        assistant: String,
    ) -> Result<String> {
        let message = |role, text: String| {
            (!text.trim().is_empty()).then_some(CaptureMessage {
                source_message_key: None,
                ordinal: None,
                role,
                text,
                status: MessageStatus::Final,
                created_at: None,
            })
        };
        let snapshot = CaptureSnapshot {
            schema_version: 1,
            provider,
            source_kind: Source::Manual,
            source_key: None,
            session_key: uuid::Uuid::new_v4().to_string(),
            title: Some(title),
            source_url: None,
            observed_at: now(),
            completeness: Completeness::Full,
            messages: [
                message(Role::User, user),
                message(Role::Assistant, assistant),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        self.ingest_snapshot(&serde_json::to_vec(&snapshot).map_err(|_| CoreError::InvalidInput)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_preserve_roles_and_timestamps_and_are_idempotent() {
        let data = br#"{"schema_version":1,"conversations":[
            {"provider":"gemini","title":"Fixture","created_at":123,"messages":[
                {"role":"unknown","content":"Unknown fixture","created_at":456},
                {"role":"assistant","content":"Assistant fixture"}
            ]}
        ]}"#;
        let mut store = Store::memory().unwrap();
        for _ in 0..2 {
            let plan = ImportPlan::parse(data).unwrap();
            let fingerprint = plan.preview().fingerprint.clone();
            assert_eq!(plan.preview().messages, 2);
            assert_eq!(
                plan.commit(&mut store, &fingerprint, &AtomicBool::new(false))
                    .unwrap(),
                1
            );
        }
        let results = store.search_keywords("", 0, 20).unwrap();
        assert_eq!(results.len(), 1);
        let detail = store.conversation(&results[0].conversation_id).unwrap();
        assert_eq!(detail.conversation.created_at, Some(123));
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[0].role, "unknown");
        assert_eq!(detail.messages[0].created_at, Some(456));

        assert!(ImportPlan::parse(b"{invalid").is_err());
        let plan = ImportPlan::parse(data).unwrap();
        let fingerprint = plan.preview().fingerprint.clone();
        assert!(matches!(
            plan.commit(&mut store, &fingerprint, &AtomicBool::new(true)),
            Err(CoreError::Cancelled)
        ));

        let id = store
            .paste_conversation(
                Provider::Claude,
                "Manual".into(),
                "My question".into(),
                "Local answer".into(),
            )
            .unwrap();
        let detail = store.conversation(&id).unwrap();
        assert_eq!(
            detail
                .messages
                .iter()
                .map(|turn| turn.role.as_str())
                .collect::<Vec<_>>(),
            ["user", "assistant"]
        );
    }
}
