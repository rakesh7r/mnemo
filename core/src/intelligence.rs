use crate::types::{CoreError, Result};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IntelligenceKind {
    #[default]
    Disabled,
    Codex,
    ClaudeCode,
    Ollama,
    DirectApi,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Disabled,
    Missing,
    UnsupportedVersion,
    AuthRequired,
    PolicyBlocked,
    Ready,
    RateLimited,
    Offline,
    Error,
}

#[derive(Serialize)]
pub struct Discovery {
    pub kind: IntelligenceKind,
    pub health: Health,
    pub version: Option<String>,
    pub binary: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
pub struct Capabilities {
    pub generation: bool,
    pub local: bool,
    pub tool_free: bool,
    pub max_request_bytes: usize,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    ExtractItems,
    SummarizeBoard,
    SuggestTitle,
    AnswerQuestion,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct SourceWindow {
    pub message_id: String,
    pub revision: u32,
    #[serde(default)]
    pub start_offset: usize,
    pub role: String,
    pub text: String,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct GenerationRequest {
    pub id: String,
    pub operation: Operation,
    pub schema_version: u32,
    pub provider: IntelligenceKind,
    pub model: String,
    pub sources: Vec<SourceWindow>,
    pub question: Option<String>,
    pub consent_generation: u64,
}

#[derive(Deserialize, Serialize)]
pub struct GenerationResponse {
    pub result: serde_json::Value,
    pub provider: IntelligenceKind,
    pub model: String,
    pub reported_tokens: Option<u64>,
}

pub trait IntelligenceProvider: Send + Sync {
    fn discover(&self) -> Discovery;
    fn health_check(&self) -> Health;
    fn capabilities(&self) -> Capabilities;
    fn generate(
        &self,
        request: &GenerationRequest,
        cancel: &AtomicBool,
    ) -> Result<GenerationResponse>;
    fn cancel(&self, cancel: &AtomicBool) {
        cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub struct Disabled;

impl IntelligenceProvider for Disabled {
    fn discover(&self) -> Discovery {
        Discovery {
            kind: IntelligenceKind::Disabled,
            health: Health::Disabled,
            version: None,
            binary: None,
        }
    }

    fn health_check(&self) -> Health {
        Health::Disabled
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            generation: false,
            local: true,
            tool_free: true,
            max_request_bytes: 0,
        }
    }

    fn generate(&self, _: &GenerationRequest, _: &AtomicBool) -> Result<GenerationResponse> {
        Err(CoreError::ProviderUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{knowledge::Kind, store::Store};

    #[test]
    fn disabled_intelligence_works_with_manual_workspace() {
        let provider = Disabled;
        assert_eq!(provider.discover().health, Health::Disabled);
        assert!(!provider.capabilities().generation);
        let request = GenerationRequest {
            id: "fixture".into(),
            operation: Operation::ExtractItems,
            schema_version: 1,
            provider: IntelligenceKind::Disabled,
            model: "".into(),
            sources: Vec::new(),
            question: None,
            consent_generation: 0,
        };
        assert!(matches!(
            provider.generate(&request, &AtomicBool::new(false)),
            Err(CoreError::ProviderUnavailable)
        ));
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Local", "", "blue").unwrap();
        store
            .add_manual_item(&board, Kind::Idea, "Manual idea", "")
            .unwrap();
        assert_eq!(store.board_items(&board).unwrap().len(), 1);
    }
}
