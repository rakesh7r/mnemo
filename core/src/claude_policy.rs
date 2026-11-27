use crate::{
    cli_discovery,
    intelligence::{
        Capabilities, Discovery, GenerationRequest, GenerationResponse, Health, IntelligenceKind,
        IntelligenceProvider,
    },
    subprocess,
    types::{CoreError, Result},
};
use std::{path::PathBuf, sync::atomic::AtomicBool};

pub struct ClaudeCode {
    pub binary: Option<PathBuf>,
}

impl IntelligenceProvider for ClaudeCode {
    fn discover(&self) -> Discovery {
        let kind = IntelligenceKind::ClaudeCode;
        let binary = cli_discovery::find_binary(kind, self.binary.as_deref()).ok();
        let version = binary.as_ref().and_then(subprocess::version);
        cli_discovery::classify(kind, binary.as_ref(), version.as_deref(), false, false)
    }
    fn health_check(&self) -> Health {
        self.discover().health
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            generation: false,
            local: false,
            tool_free: false,
            max_request_bytes: 0,
        }
    }
    fn generate(&self, _: &GenerationRequest, _: &AtomicBool) -> Result<GenerationResponse> {
        Err(CoreError::PolicyBlocked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intelligence::Operation;

    #[test]
    fn claude_consumer_inference_refuses_before_any_transport() {
        let provider = ClaudeCode {
            binary: Some(PathBuf::from("/path-that-must-not-be-opened")),
        };
        let request = GenerationRequest {
            id: "fixture".into(),
            operation: Operation::ExtractItems,
            schema_version: 1,
            provider: IntelligenceKind::ClaudeCode,
            model: "fixture".into(),
            sources: Vec::new(),
            question: None,
            consent_generation: 0,
        };
        assert!(!provider.capabilities().generation);
        assert!(matches!(
            provider.generate(&request, &AtomicBool::new(false)),
            Err(CoreError::PolicyBlocked)
        ));
    }
}
