use crate::capture::reconcile_on;
use crate::store::Store;
use crate::types::{
    hash, now, CaptureMessage, CaptureSnapshot, Completeness, CoreError, MessageStatus, Provider,
    Result, Role, Source,
};
use rusqlite::params;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use uuid::Uuid;

pub const MAX_TRANSCRIPT: usize = 8 * 1024 * 1024;
pub const MAX_LINE: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CliKind {
    Codex,
    ClaudeCode,
}

impl CliKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Codex => "codex_cli",
            Self::ClaudeCode => "claude_code_cli",
        }
    }
    fn source(self) -> (Provider, Source, &'static str) {
        match self {
            Self::Codex => (Provider::Chatgpt, Source::CodexCli, "Codex CLI"),
            Self::ClaudeCode => (Provider::Claude, Source::ClaudeCodeCli, "Claude Code"),
        }
    }
}

#[derive(Clone)]
pub struct Transcript {
    kind: CliKind,
    session: Option<String>,
    project: Option<String>,
    created: Option<String>,
    turns: Vec<Turn>,
    partial: bool,
    metadata: bool,
    generated: bool,
    occurrences: HashMap<String, u32>,
}

#[derive(Clone)]
struct Turn {
    id: String,
    role: Role,
    text: String,
    time: Option<String>,
}

#[derive(Serialize)]
pub struct TranscriptPreview {
    pub session: String,
    pub messages: usize,
    pub partial: bool,
    pub title: String,
}

impl Transcript {
    pub fn new(kind: CliKind, project_metadata: bool) -> Self {
        Self {
            kind,
            session: None,
            project: None,
            created: None,
            turns: Vec::new(),
            partial: false,
            metadata: project_metadata,
            generated: false,
            occurrences: HashMap::new(),
        }
    }

    pub fn parse(kind: CliKind, bytes: &[u8], project_metadata: bool) -> Result<Self> {
        if bytes.len() > MAX_TRANSCRIPT {
            return Err(CoreError::InvalidInput);
        }
        let mut transcript = Self::new(kind, project_metadata);
        let mut lines = bytes.split_inclusive(|byte| *byte == b'\n');
        for line in &mut lines {
            if !line.ends_with(b"\n") {
                transcript.partial = true;
                break;
            }
            transcript.push(line)?;
        }
        transcript.preview()?;
        Ok(transcript)
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_LINE {
            self.partial = true;
            return Ok(());
        }
        let Ok(value) = serde_json::from_slice::<Value>(bytes) else {
            self.partial = true;
            return Ok(());
        };
        match self.kind {
            CliKind::Codex => self.codex(&value),
            CliKind::ClaudeCode => self.claude_code(&value),
        }
    }

    fn codex(&mut self, row: &Value) -> Result<()> {
        let item = &row["payload"];
        match row["type"].as_str() {
            Some("session_meta") if self.session.is_none() => {
                if item["source"].as_str() != Some("cli") {
                    self.generated = true;
                    return Ok(());
                }
                self.session = uuid(item["id"].as_str());
                self.created = timestamp(item["timestamp"].as_str());
                self.project = self.project_label(&item["cwd"]);
                self.generated |= item["originator"]
                    .as_str()
                    .is_some_and(|name| name.to_ascii_lowercase().contains("mnemo"));
            }
            Some("response_item")
                if self.session.is_some() && item["type"].as_str() == Some("message") =>
            {
                let Some(role) = role(item["role"].as_str()) else {
                    return Ok(());
                };
                let expected = if role == Role::User {
                    "input_text"
                } else {
                    "output_text"
                };
                let Some(parts) = item["content"].as_array() else {
                    return Ok(());
                };
                let text = parts
                    .iter()
                    .filter(|part| part["type"].as_str() == Some(expected))
                    .filter_map(|part| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                self.add_turn(role, text, item["id"].as_str(), row["timestamp"].as_str())?;
            }
            _ => {}
        }
        Ok(())
    }

    fn claude_code(&mut self, row: &Value) -> Result<()> {
        if row["isSidechain"].as_bool() == Some(true)
            || row["isMeta"].as_bool() == Some(true)
            || row["isVisibleInTranscriptOnly"].as_bool() == Some(true)
        {
            return Ok(());
        }
        let message = &row["message"];
        let Some(kind) = role(row["type"].as_str()) else {
            return Ok(());
        };
        if role(message["role"].as_str()) != Some(kind) {
            return Ok(());
        }
        let Some(session) = uuid(row["sessionId"].as_str()) else {
            return Ok(());
        };
        if let Some(previous) = &self.session {
            if previous != &session {
                self.partial = true;
                return Ok(());
            }
        } else {
            self.session = Some(session);
            self.created = timestamp(row["timestamp"].as_str());
            self.project = self.project_label(&row["cwd"]);
        }
        let key = uuid(row["uuid"].as_str()).ok_or(CoreError::InvalidInput)?;
        let content = &message["content"];
        let text = if let Some(text) = content.as_str() {
            text.to_owned()
        } else if let Some(parts) = content.as_array() {
            parts
                .iter()
                .filter(|part| part["type"].as_str() == Some("text"))
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        } else {
            return Ok(());
        };
        self.add_turn(kind, text, Some(&key), row["timestamp"].as_str())
    }

    fn project_label(&self, cwd: &Value) -> Option<String> {
        if !self.metadata {
            return None;
        }
        Path::new(cwd.as_str()?)
            .file_name()?
            .to_str()
            .filter(|label| label.len() <= 256 && !label.contains('\0'))
            .map(str::to_owned)
    }

    fn add_turn(
        &mut self,
        role: Role,
        text: String,
        key: Option<&str>,
        time: Option<&str>,
    ) -> Result<()> {
        let trim = text.trim();
        if trim.is_empty()
            || text.contains('\0')
            || trim.starts_with("<environment_context>")
            || trim.starts_with("# AGENTS.md instructions")
            || [
                "<system-reminder>",
                "<local-command-stdout>",
                "<local-command-stderr>",
            ]
            .iter()
            .any(|marker| trim.contains(marker))
        {
            return Ok(());
        }
        if self.turns.len() >= 10_000 {
            return Err(CoreError::InvalidInput);
        }
        let id = if let Some(key) = key.filter(|key| !key.is_empty() && key.len() <= 512) {
            format!("event:{}", hash(key))
        } else {
            let fingerprint = hash(&format!("{}\0{}", role.key(), text));
            let next = self.occurrences.entry(fingerprint.clone()).or_default();
            *next += 1;
            format!("turn:{fingerprint}:{next}")
        };
        if let Some(previous) = self.turns.iter_mut().find(|turn| turn.id == id) {
            *previous = Turn {
                id,
                role,
                text,
                time: timestamp(time),
            };
        } else {
            self.turns.push(Turn {
                id,
                role,
                text,
                time: timestamp(time),
            });
        }
        Ok(())
    }

    pub fn preview(&self) -> Result<TranscriptPreview> {
        if self.generated || self.turns.is_empty() {
            return Err(CoreError::InvalidInput);
        }
        let session = self.session.clone().ok_or(CoreError::InvalidInput)?;
        let (_, _, label) = self.kind.source();
        Ok(TranscriptPreview {
            session,
            messages: self.turns.len(),
            partial: self.partial,
            title: self.project.as_ref().map_or_else(
                || label.to_owned(),
                |project| format!("{label} · {project}"),
            ),
        })
    }

    pub fn commit(&self, store: &mut Store) -> Result<String> {
        let preview = self.preview()?;
        let (provider, source_kind, _) = self.kind.source();
        let tx = store.db.transaction()?;
        let excluded: bool=tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM excluded_cli_sessions WHERE source_kind=?1 AND session_id=?2)",
            params![self.kind.key(),preview.session],|row|row.get(0),
        )?;
        if excluded {
            return Err(CoreError::ConsentRequired);
        }

        let time = |value: Option<&str>| -> Result<Option<i64>> {
            Ok(tx.query_row(
                "SELECT CAST(unixepoch(?1,'subsec')*1000 AS INTEGER)",
                [value],
                |row| row.get(0),
            )?)
        };
        let created = time(self.created.as_deref())?;
        let mut messages = Vec::new();
        for turn in &self.turns {
            messages.push(CaptureMessage {
                source_message_key: Some(turn.id.clone()),
                ordinal: None,
                role: turn.role,
                text: turn.text.clone(),
                status: MessageStatus::Final,
                created_at: time(turn.time.as_deref())?,
            });
        }
        let snapshot = CaptureSnapshot {
            schema_version: 1,
            provider,
            source_kind,
            source_key: Some(preview.session.clone()),
            session_key: preview.session,
            title: Some(preview.title),
            source_url: None,
            observed_at: now(),
            completeness: Completeness::Partial,
            messages,
        };
        let bytes = serde_json::to_vec(&snapshot).map_err(|_| CoreError::InvalidInput)?;
        let id = reconcile_on(&tx, crate::capture::decode_capture(&bytes)?)?;
        tx.execute(
            "UPDATE conversations SET created_at=COALESCE(created_at,?2) WHERE id=?1",
            params![id, created],
        )?;
        tx.commit()?;
        Ok(id)
    }
}

impl Store {
    pub fn exclude_cli_session(&mut self, kind: CliKind, session: &str) -> Result<()> {
        let session = uuid(Some(session)).ok_or(CoreError::InvalidInput)?;
        self.db.execute(
            "INSERT OR IGNORE INTO excluded_cli_sessions(source_kind,session_id) VALUES(?1,?2)",
            params![kind.key(), session],
        )?;
        Ok(())
    }
}
fn uuid(value: Option<&str>) -> Option<String> {
    Uuid::parse_str(value?).ok().map(|id| id.to_string())
}

fn timestamp(value: Option<&str>) -> Option<String> {
    let value = value?;
    (value.len() >= 20
        && value.len() <= 40
        && value.as_bytes().get(10) == Some(&b'T')
        && (value.ends_with('Z')
            || value
                .as_bytes()
                .iter()
                .skip(19)
                .any(|byte| matches!(byte, b'+' | b'-'))))
    .then(|| value.to_owned())
}

fn role(value: Option<&str>) -> Option<Role> {
    match value {
        Some("user") => Some(Role::User),
        Some("assistant") => Some(Role::Assistant),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_transcript_replays_partial_and_rotated_history() {
        let bytes = include_bytes!("../../fixtures/codex-synthetic.jsonl");
        let mut store = Store::memory().unwrap();
        let transcript = Transcript::parse(CliKind::Codex, bytes, false).unwrap();
        assert!(transcript.preview().unwrap().partial);
        let id = transcript.commit(&mut store).unwrap();
        let repeated = Transcript::parse(CliKind::Codex, bytes, false).unwrap();
        assert_eq!(repeated.commit(&mut store).unwrap(), id);
        let item = store.conversation(&id).unwrap();
        assert_eq!(item.conversation.source_kind, "codex_cli");
        assert!(item.conversation.created_at.is_some());
        assert_eq!(item.messages.len(), 2);
        assert_eq!(item.messages[1].content, "Fixture reply");
        assert_eq!(item.conversation.title, "Codex CLI");
    }

    #[test]
    fn claude_code_transcript_ignores_tools_and_unknown_events() {
        let bytes = include_bytes!("../../fixtures/claude-code-synthetic.jsonl");
        let mut store = Store::memory().unwrap();
        let transcript = Transcript::parse(CliKind::ClaudeCode, bytes, true).unwrap();
        let id = transcript.commit(&mut store).unwrap();
        assert_eq!(transcript.commit(&mut store).unwrap(), id);
        let detail = store.conversation(&id).unwrap();
        assert_eq!(detail.conversation.source_kind, "claude_code_cli");
        assert_eq!(detail.conversation.title, "Claude Code · fixture");
        assert_eq!(detail.messages.len(), 2);
        assert_eq!(detail.messages[1].content, "Fixture reply");
        assert!(detail.messages[0].created_at.is_some());
    }

    #[test]
    fn generated_and_unidentified_cli_sessions_fail_closed() {
        let data = include_str!("../../fixtures/codex-synthetic.jsonl");
        let generated = data.replace("codex_cli_rs", "mnemo");
        assert!(Transcript::parse(CliKind::Codex, generated.as_bytes(), false).is_err());
        let unknown = data.replace("12345678-1234-4234-8000-123456789abc", "unknown");
        assert!(Transcript::parse(CliKind::Codex, unknown.as_bytes(), false).is_err());
        let approved = Transcript::parse(CliKind::Codex, data.as_bytes(), false).unwrap();
        let mut store = Store::memory().unwrap();
        store
            .exclude_cli_session(CliKind::Codex, &approved.preview().unwrap().session)
            .unwrap();
        assert!(matches!(
            approved.commit(&mut store),
            Err(CoreError::ConsentRequired)
        ));
        assert!(store.search_keywords("", 0, 20).unwrap().is_empty());
    }
}
