use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Chatgpt,
    Claude,
    Gemini,
    Unknown,
}

impl Provider {
    pub fn key(self) -> &'static str {
        match self {
            Self::Chatgpt => "chatgpt",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Unknown => "unknown",
        }
    }

    fn host(self) -> Option<&'static str> {
        match self {
            Self::Chatgpt => Some("chatgpt.com"),
            Self::Claude => Some("claude.ai"),
            Self::Gemini => Some("gemini.google.com"),
            Self::Unknown => None,
        }
    }

    pub fn safe_url(self, url: &str) -> Option<String> {
        let rest = url.strip_prefix("https://")?;
        let (host, path) = rest.split_once('/')?;
        if self.host()? != host {
            return None;
        }
        let path = path.split(['?', '#']).next()?;
        let (prefix, id) = path.split_once('/')?;
        let allowed_prefix = match self {
            Self::Chatgpt => "c",
            Self::Claude => "chat",
            Self::Gemini => "app",
            Self::Unknown => return None,
        };
        if prefix != allowed_prefix
            || id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return None;
        }
        Some(format!("https://{host}/{prefix}/{id}"))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Native,
    Browser,
    Import,
    Manual,
    CodexCli,
    ClaudeCodeCli,
}

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Browser => "browser",
            Self::Import => "import",
            Self::Manual => "manual",
            Self::CodexCli => "codex_cli",
            Self::ClaudeCodeCli => "claude_code_cli",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
    Unknown,
}

impl Role {
    pub fn key(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageStatus {
    Streaming,
    Final,
    Partial,
}

impl MessageStatus {
    pub fn key(self) -> &'static str {
        match self {
            Self::Streaming => "streaming",
            Self::Final => "final",
            Self::Partial => "partial",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Full,
    Partial,
    Unknown,
}

impl Completeness {
    pub fn key(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Partial => "partial",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureMessage {
    pub source_message_key: Option<String>,
    pub ordinal: Option<u32>,
    pub role: Role,
    pub text: String,
    pub status: MessageStatus,
    pub created_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureSnapshot {
    pub schema_version: u32,
    pub provider: Provider,
    pub source_kind: Source,
    pub source_key: Option<String>,
    pub session_key: String,
    pub title: Option<String>,
    pub source_url: Option<String>,
    pub observed_at: i64,
    pub completeness: Completeness,
    pub messages: Vec<CaptureMessage>,
}

#[derive(Debug, uniffi::Error)]
pub enum CoreError {
    InvalidInput,
    Storage,
    DatabaseInUse,
    ModelUnavailable,
    ModelIntegrity,
    ProviderUnavailable,
    PolicyBlocked,
    RateLimited,
    Transport,
    Timeout,
    OutputLimit,
    ConsentRequired,
    Cancelled,
    NotFound,
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidInput => "Invalid input",
            Self::Storage => "Local storage operation failed",
            Self::DatabaseInUse => "Local database is already open in Mnemo",
            Self::ModelUnavailable => "Local embedding model or runtime unavailable",
            Self::ModelIntegrity => "Local embedding model failed integrity checks",
            Self::ProviderUnavailable => "The selected intelligence provider is unavailable",
            Self::PolicyBlocked => "Provider use is blocked by policy or isolation requirements",
            Self::RateLimited => "The daily intelligence limit has been reached",
            Self::Transport => "Provider transport failed",
            Self::Timeout => "Provider timed out",
            Self::OutputLimit => "Provider output exceeded its limit",
            Self::ConsentRequired => "Capture consent required",
            Self::Cancelled => "Operation cancelled",
            Self::NotFound => "Local record not found",
        })
    }
}

impl std::error::Error for CoreError {}

impl From<rusqlite::Error> for CoreError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;

pub fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .nfc()
        .collect()
}

pub fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_enums_round_trip_and_reject_unknown_values() {
        for provider in [
            Provider::Chatgpt,
            Provider::Claude,
            Provider::Gemini,
            Provider::Unknown,
        ] {
            let json = serde_json::to_string(&provider).unwrap();
            assert_eq!(serde_json::from_str::<Provider>(&json).unwrap(), provider);
        }
        for role in [Role::User, Role::Assistant, Role::Unknown] {
            let json = serde_json::to_string(&role).unwrap();
            assert_eq!(serde_json::from_str::<Role>(&json).unwrap(), role);
        }
        assert!(serde_json::from_str::<Provider>(r#""other""#).is_err());
        assert!(serde_json::from_str::<Role>(r#""system""#).is_err());
    }
}
