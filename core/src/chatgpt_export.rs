use crate::import::{ImportPlan, ImportedConversation, ImportedMessage};
use crate::types::{CoreError, Provider, Result, Role};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
struct ExportConversation {
    id: Option<String>,
    conversation_id: Option<String>,
    title: Option<String>,
    create_time: Option<f64>,
    current_node: Option<String>,
    mapping: HashMap<String, Node>,
}

#[derive(Deserialize)]
struct Node {
    parent: Option<String>,
    message: Option<ExportMessage>,
}

#[derive(Deserialize)]
struct ExportMessage {
    id: Option<String>,
    author: Author,
    content: Option<Content>,
    create_time: Option<f64>,
    metadata: Option<Metadata>,
}

#[derive(Deserialize)]
struct Author {
    role: String,
}

#[derive(Deserialize)]
struct Content {
    content_type: String,
    #[serde(default)]
    parts: Vec<Value>,
}

#[derive(Deserialize)]
struct Metadata {
    #[serde(default)]
    is_visually_hidden_from_conversation: bool,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<ImportPlan> {
    let exports: Vec<ExportConversation> =
        serde_json::from_slice(bytes).map_err(|_| CoreError::InvalidInput)?;
    let mut conversations = Vec::with_capacity(exports.len());
    let mut skipped = 0;
    for export in exports {
        let Some(branch) = active_branch(&export) else {
            skipped += 1;
            continue;
        };
        let mut messages = Vec::new();
        for (key, node) in branch {
            let Some(message) = &node.message else {
                continue;
            };
            let role = match message.author.role.as_str() {
                "user" => Role::User,
                "assistant" => Role::Assistant,
                _ => {
                    skipped += 1;
                    continue;
                }
            };
            if message
                .metadata
                .as_ref()
                .is_some_and(|metadata| metadata.is_visually_hidden_from_conversation)
            {
                skipped += 1;
                continue;
            }
            let Some(content) = &message.content else {
                skipped += 1;
                continue;
            };
            if !matches!(content.content_type.as_str(), "text" | "multimodal_text") {
                skipped += 1;
                continue;
            }
            let parts: Vec<_> = content.parts.iter().filter_map(Value::as_str).collect();
            skipped += content.parts.len() - parts.len();
            let text = parts.join("\n");
            if text.trim().is_empty() {
                continue;
            }
            messages.push(ImportedMessage {
                source_message_key: Some(message.id.as_deref().unwrap_or(key).to_owned()),
                role,
                content: text,
                created_at: milliseconds(message.create_time),
            });
        }
        if messages.is_empty() {
            skipped += 1;
            continue;
        }
        conversations.push(ImportedConversation {
            provider: Provider::Chatgpt,
            source_key: export.conversation_id.or(export.id),
            title: export.title,
            created_at: milliseconds(export.create_time),
            messages,
        });
    }
    ImportPlan::prepare(conversations, "chatgpt_export", skipped, bytes)
}

fn active_branch(export: &ExportConversation) -> Option<Vec<(&str, &Node)>> {
    let tip = match export.current_node.as_deref() {
        Some(tip) => tip,
        None => {
            let parents: HashSet<_> = export
                .mapping
                .values()
                .filter_map(|node| node.parent.as_deref())
                .collect();
            let mut leaves = export
                .mapping
                .keys()
                .filter(|key| !parents.contains(key.as_str()));
            let leaf = leaves.next()?;
            if leaves.next().is_some() {
                return None;
            }
            leaf
        }
    };
    let mut branch = Vec::new();
    let mut visited = HashSet::new();
    let mut next = Some(tip);
    while let Some(key) = next {
        if !visited.insert(key) {
            return None;
        }
        let node = export.mapping.get(key)?;
        branch.push((key, node));
        next = node.parent.as_deref();
    }
    branch.reverse();
    Some(branch)
}

fn milliseconds(seconds: Option<f64>) -> Option<i64> {
    let millis = seconds? * 1000.0;
    (millis.is_finite() && (-(i64::MAX as f64)..i64::MAX as f64).contains(&millis))
        .then(|| millis.round() as i64)
}

#[cfg(test)]
mod tests {
    use crate::{import::ImportPlan, store::Store};
    use std::sync::atomic::AtomicBool;

    #[test]
    fn imports_the_active_branch_and_counts_nontext_parts() {
        let data = include_bytes!("../../fixtures/chatgpt-export.json");
        let plan = ImportPlan::parse(data).unwrap();
        assert_eq!(plan.preview().conversations, 1);
        assert_eq!(plan.preview().messages, 2);
        assert_eq!(plan.preview().skipped, 1);
        let fingerprint = plan.preview().fingerprint.clone();
        let mut store = Store::memory().unwrap();
        plan.commit(&mut store, &fingerprint, &AtomicBool::new(false))
            .unwrap();
        let id = &store.search_keywords("", 0, 20).unwrap()[0].conversation_id;
        let detail = store.conversation(id).unwrap();
        assert_eq!(detail.conversation.created_at, Some(100_250));
        assert_eq!(&detail.messages[0].content, "Fixture question");
        assert_eq!(
            &detail.messages[1].content,
            "Active answer\nSecond text part"
        );
        assert_eq!(detail.messages[1].created_at, None);
    }
}
