use crate::{
    intelligence::{GenerationRequest, IntelligenceKind, SourceWindow},
    types::{hash, CoreError, Result},
};
use serde::Serialize;

#[derive(Clone)]
pub struct Candidate {
    pub provider: String,
    pub excluded: bool,
    pub source: SourceWindow,
}

#[derive(Clone, Serialize)]
pub struct PayloadPreview {
    pub fingerprint: String,
    pub provider: IntelligenceKind,
    pub exact_json: String,
    pub source_providers: Vec<String>,
    pub requires_cross_provider_approval: bool,
    pub excluded_sources: usize,
    pub redacted_sources: usize,
    pub redacted_question: bool,
}

pub struct Prepared {
    request: GenerationRequest,
    preview: PayloadPreview,
}

impl Prepared {
    pub fn preview(&self) -> &PayloadPreview {
        &self.preview
    }
    pub fn approve(
        self,
        fingerprint: &str,
        generation: u64,
        approved: bool,
        cross_provider: bool,
    ) -> Result<GenerationRequest> {
        if !approved
            || fingerprint != self.preview.fingerprint
            || generation != self.request.consent_generation
            || (self.preview.requires_cross_provider_approval && !cross_provider)
        {
            return Err(CoreError::ConsentRequired);
        }
        Ok(self.request)
    }
}

pub fn prepare(mut request: GenerationRequest, candidates: Vec<Candidate>) -> Result<Prepared> {
    let destination = match request.provider {
        IntelligenceKind::Codex => Some("chatgpt"),
        IntelligenceKind::ClaudeCode => Some("claude"),
        IntelligenceKind::DirectApi => Some(""),
        IntelligenceKind::Ollama => None,
        IntelligenceKind::Disabled => return Err(CoreError::ProviderUnavailable),
    };
    let mut providers = std::collections::BTreeSet::new();
    let mut excluded_sources = 0;
    let mut redacted_sources = 0;
    let mut redacted_question = false;
    if let Some(question) = request.question.as_mut() {
        let (text, redacted) = crate::secrets::redact(question);
        *question = text;
        redacted_question = redacted;
    }
    request.sources.clear();
    for candidate in candidates.into_iter().take(12) {
        if candidate.excluded {
            excluded_sources += 1;
            continue;
        }
        if crate::secrets::redact(&candidate.source.text).1 {
            redacted_sources += 1;
            continue;
        }
        providers.insert(candidate.provider);
        request.sources.push(candidate.source);
    }
    if request.sources.is_empty() {
        return Err(CoreError::InvalidInput);
    }
    let exact_json = serde_json::to_string(&request).map_err(|_| CoreError::InvalidInput)?;
    if exact_json.len() > 28 * 1024 {
        return Err(CoreError::InvalidInput);
    }
    let preview = PayloadPreview {
        fingerprint: hash(&exact_json),
        provider: request.provider,
        exact_json,
        requires_cross_provider_approval: destination
            .is_some_and(|target| providers.iter().any(|origin| origin != target)),
        source_providers: providers.into_iter().collect(),
        excluded_sources,
        redacted_sources,
        redacted_question,
    };
    Ok(Prepared { request, preview })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::intelligence::Operation;

    pub fn request(kind: IntelligenceKind) -> GenerationRequest {
        GenerationRequest {
            id: "preview".into(),
            operation: Operation::AnswerQuestion,
            schema_version: 1,
            provider: kind,
            model: "fixture".into(),
            sources: Vec::new(),
            question: Some("What is the plan?".into()),
            consent_generation: 3,
        }
    }
    pub fn candidate(provider: &str, text: &str, excluded: bool) -> Candidate {
        Candidate {
            provider: provider.into(),
            excluded,
            source: SourceWindow {
                message_id: "message".into(),
                revision: 1,
                start_offset: 0,
                role: "user".into(),
                text: text.into(),
            },
        }
    }

    #[test]
    fn payload_requires_exact_generation_and_cross_provider_approval() {
        let prep = || {
            prepare(
                request(IntelligenceKind::Codex),
                vec![candidate("claude", "fixture", false)],
            )
            .unwrap()
        };
        let fingerprint = prep().preview().fingerprint.clone();
        assert!(matches!(
            prep().approve(&fingerprint, 3, false, true),
            Err(CoreError::ConsentRequired)
        ));
        assert!(prep().approve(&fingerprint, 4, true, true).is_err());
        assert!(prep().approve(&fingerprint, 3, true, false).is_err());
        assert!(prep().approve("changed", 3, true, true).is_err());
        assert_eq!(
            prep().approve(&fingerprint, 3, true, true).unwrap().sources[0].text,
            "fixture"
        );
    }
}
