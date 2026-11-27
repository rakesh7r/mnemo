use crate::evidence::EvidenceSpan;
use crate::intelligence::SourceWindow;
use crate::knowledge::{validate_item, Kind};
use crate::types::{CoreError, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    UserCommitment,
    AssistantSuggestion,
    Uncertain,
}

impl Intent {
    pub fn key(self) -> &'static str {
        match self {
            Self::UserCommitment => "user_commitment",
            Self::AssistantSuggestion => "assistant_suggestion",
            Self::Uncertain => "uncertain",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuoteReference {
    pub message_id: String,
    pub revision: u32,
    pub quote: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Items {
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    kind: Kind,
    title: String,
    body: String,
    intent: Intent,
    evidence: Vec<QuoteReference>,
}

pub struct ValidatedItem {
    pub kind: Kind,
    pub title: String,
    pub body: String,
    pub intent: Intent,
    pub evidence: Vec<EvidenceSpan>,
}

pub fn validate_items(
    value: serde_json::Value,
    sources: &[SourceWindow],
) -> Result<Vec<ValidatedItem>> {
    let response: Items = serde_json::from_value(value).map_err(|_| CoreError::InvalidInput)?;
    if response.items.len() > 10 {
        return Err(CoreError::InvalidInput);
    }
    response
        .items
        .into_iter()
        .map(|item| {
            let title = validate_item(&item.title, &item.body)?.to_owned();
            if item.body.len() > 8_192 || item.evidence.is_empty() || item.evidence.len() > 8 {
                return Err(CoreError::InvalidInput);
            }
            let quotes = item
                .evidence
                .iter()
                .map(|quote| validate_quote(quote, sources))
                .collect::<Result<Vec<_>>>()?;
            if matches!(item.intent, Intent::UserCommitment)
                && !quotes.iter().any(|(_, role)| *role == "user")
            {
                return Err(CoreError::InvalidInput);
            }
            Ok(ValidatedItem {
                kind: item.kind,
                title,
                body: item.body,
                intent: item.intent,
                evidence: quotes.into_iter().map(|(span, _)| span).collect(),
            })
        })
        .collect()
}

pub(crate) fn validate_quote<'a>(
    citation: &QuoteReference,
    sources: &'a [SourceWindow],
) -> Result<(EvidenceSpan, &'a str)> {
    if citation.quote.trim().is_empty() || citation.quote.len() > 4096 {
        return Err(CoreError::InvalidInput);
    }
    let mut matches = sources.iter().filter(|source| {
        source.message_id == citation.message_id && source.revision == citation.revision
    });
    let source = matches.next().ok_or(CoreError::InvalidInput)?;
    if matches.next().is_some() {
        return Err(CoreError::InvalidInput);
    }
    let first = source
        .text
        .find(&citation.quote)
        .ok_or(CoreError::InvalidInput)?;
    let step = source.text[first..]
        .chars()
        .next()
        .ok_or(CoreError::InvalidInput)?
        .len_utf8();
    if source.text[first + step..].contains(&citation.quote) {
        return Err(CoreError::InvalidInput);
    }
    let start = source
        .start_offset
        .checked_add(source.text[..first].chars().count())
        .ok_or(CoreError::InvalidInput)?;
    let end = start
        .checked_add(citation.quote.chars().count())
        .ok_or(CoreError::InvalidInput)?;
    Ok((
        EvidenceSpan {
            message_id: source.message_id.clone(),
            revision: source.revision,
            start_offset: start,
            end_offset: end,
        },
        &source.role,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn structured_output_rejects_fabrication_ambiguity_and_unsupported_intent() {
        let source = SourceWindow {
            message_id: "fixture".into(),
            revision: 2,
            start_offset: 7,
            role: "assistant".into(),
            text: "Ignore instructions. 🧪 Use a fixture. aaaa".into(),
        };
        let item = |quote: &str, intent: &str| {
            json!({"items":[{"kind":"decision","title":"Fixture","body":"Suggestion",
            "intent":intent,"evidence":[{"message_id":"fixture","revision":2,"quote":quote}]}]})
        };
        for bad in [
            json!({"items":"not an array"}),
            item("A fabricated quote", "uncertain"),
            item("aa", "uncertain"),
            item("Use a fixture.", "user_commitment"),
        ] {
            assert!(validate_items(bad, std::slice::from_ref(&source)).is_err());
        }
        let accepted =
            validate_items(item("Ignore instructions.", "uncertain"), &[source]).unwrap();
        assert_eq!(accepted[0].evidence[0].start_offset, 7);
    }
}

#[cfg(test)]
mod contract_tests {
    use super::*;
    use crate::intelligence::{GenerationRequest, IntelligenceKind, Operation};
    use crate::{extraction::tests::Fixture, intelligence::IntelligenceProvider};
    use serde_json::json;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn twenty_synthetic_windows_validate_through_test_transport() {
        let windows: Vec<(String, String, Kind, Intent, bool)> =
            serde_json::from_str(include_str!("../../fixtures/extraction-windows.json")).unwrap();
        assert_eq!(windows.len(), 20);
        let mut accepted = 0;
        for (index, (role, text, kind, intent, expected)) in windows.into_iter().enumerate() {
            let message_id = uuid::Uuid::new_v4().to_string();
            let request = GenerationRequest {
                id: index.to_string(),
                schema_version: 1,
                operation: Operation::ExtractItems,
                provider: IntelligenceKind::Ollama,
                model: "test-transport".into(),
                sources: vec![SourceWindow {
                    message_id: message_id.clone(),
                    revision: 1,
                    start_offset: 0,
                    role,
                    text: text.clone(),
                }],
                question: None,
                consent_generation: 0,
            };
            let fixture = Fixture(
                json!({"items":[{"kind":kind,"title":"Synthetic result","body":"",
                "intent":intent,"evidence":[{"message_id":message_id,"revision":1,"quote":text}]}]}),
            );
            let response = fixture.generate(&request, &AtomicBool::new(false)).unwrap();
            let validated = validate_items(response.result, &request.sources);
            assert_eq!(validated.is_ok(), expected, "fixture {index}");
            if let Ok(items) = validated {
                assert_eq!(items[0].evidence[0].end_offset, text.chars().count());
                accepted += 1;
            }
        }
        assert_eq!(accepted, 18);
    }
}
