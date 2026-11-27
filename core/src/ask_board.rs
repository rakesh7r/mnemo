use crate::{
    api::{json, MnemoCore},
    evidence::EvidenceSpan,
    intelligence::{
        GenerationRequest, IntelligenceKind, IntelligenceProvider, Operation, SourceWindow,
    },
    intelligence_queue::Registration,
    ollama::Ollama,
    overview::{save_summary_on, SummaryBullet},
    payload::{prepare, Candidate},
    store::Store,
    structured::{validate_items, validate_quote, QuoteReference},
    types::{now, CoreError, Result},
};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

#[derive(Clone, Serialize)]
pub struct QuotedSource {
    pub provider: String,
    pub conversation_id: String,
    pub span: EvidenceSpan,
    pub quote: String,
    pub excluded: bool,
    #[serde(skip)]
    role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    answer: String,
    evidence: Vec<QuoteReference>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Summary {
    bullets: Vec<SummaryBullet>,
}

#[derive(Serialize)]
struct AnswerResult {
    answer: String,
    evidence: Vec<EvidenceSpan>,
}

impl Store {
    pub fn board_excerpts(
        &self,
        board: &str,
        query: &str,
        vector: Option<&[f32]>,
    ) -> Result<Vec<QuotedSource>> {
        if query.len() > 4096 {
            return Err(CoreError::InvalidInput);
        }
        let mut result = self.search_board(board, query, vector)?;
        if result.conversations.is_empty() && !query.trim().is_empty() {
            for token in query
                .split(|ch: char| !ch.is_alphanumeric())
                .filter(|term| term.len() > 3)
                .take(8)
            {
                let matched = self.search_board(board, token, None)?;
                result.conversations.extend(matched.conversations);
                result.excerpts.extend(matched.excerpts);
                if result.conversations.len() + result.excerpts.len() >= 12 {
                    break;
                }
            }
        }
        let mut sources = Vec::new();
        let mut used = HashSet::new();
        for pin in result.excerpts {
            if let Some(text) = pin.text {
                if used.insert(pin.span.message_id.clone()) {
                    let mut span = pin.span;
                    let quote: String = text.chars().take(512).collect();
                    span.end_offset = span.start_offset + quote.chars().count();
                    sources.push(self.source_info(span, quote)?);
                }
            }
            if sources.len() == 12 {
                return Ok(sources);
            }
        }
        for hit in result.conversations {
            if !used.insert(hit.message_id.clone()) {
                continue;
            }
            let (revision,start,text):(u32,usize,String)=self.db.query_row(
                "SELECT m.revision,COALESCE(ch.start_offset,0),COALESCE(ch.text,substr(m.content,1,512))
                 FROM messages m LEFT JOIN chunks ch ON ch.message_id=m.id AND ch.revision=m.revision AND ch.text=?2
                 WHERE m.id=?1 AND m.status='final' ORDER BY ch.rowid LIMIT 1",
                params![hit.message_id,hit.snippet],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
            )?;
            let quote: String = text.chars().take(512).collect();
            if quote.trim().is_empty() {
                continue;
            }
            let span = EvidenceSpan {
                message_id: hit.message_id,
                revision,
                start_offset: start,
                end_offset: start + quote.chars().count(),
            };
            sources.push(self.source_info(span, quote)?);
            if sources.len() == 12 {
                break;
            }
        }
        Ok(sources)
    }

    fn source_info(&self, span: EvidenceSpan, quote: String) -> Result<QuotedSource> {
        let (provider,conversation_id,role,excluded)=self.db.query_row(
            "SELECT c.provider,c.id,m.role,EXISTS(SELECT 1 FROM intelligence_exclusions WHERE conversation_id=c.id)
             FROM messages m JOIN conversations c ON c.id=m.conversation_id WHERE m.id=?1 AND m.status='final'",
            [&span.message_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
        )?;
        Ok(QuotedSource {
            provider,
            conversation_id,
            span,
            quote,
            excluded,
            role,
        })
    }
}

fn answer(value: serde_json::Value, sources: &[SourceWindow]) -> Result<AnswerResult> {
    let answer: Answer = serde_json::from_value(value).map_err(|_| CoreError::InvalidInput)?;
    if answer.answer.len() > 12_000
        || answer.evidence.len() > 12
        || (!answer.answer.trim().is_empty() && answer.evidence.is_empty())
    {
        return Err(CoreError::InvalidInput);
    }
    let evidence = answer
        .evidence
        .iter()
        .map(|citation| validate_quote(citation, sources).map(|value| value.0))
        .collect::<Result<Vec<_>>>()?;
    Ok(AnswerResult {
        answer: answer.answer,
        evidence,
    })
}

#[uniffi::export]
impl MnemoCore {
    pub fn ask_board_excerpts(&self, board: String, question: String) -> Result<String> {
        self.worker.call(move |store, model| {
            let vector = model
                .as_ref()
                .filter(|_| !question.trim().is_empty() && question.len() <= 4096)
                .and_then(|model| model.embed_query(&question).ok());
            json(&store.board_excerpts(&board, &question, vector.as_deref())?)
        })
    }

    pub fn preview_board_analysis(
        &self,
        board: String,
        question: String,
        operation: String,
    ) -> Result<String> {
        let operation = match operation.as_str() {
            "answer_question" if !question.trim().is_empty() => Operation::AnswerQuestion,
            "extract_items" => Operation::ExtractItems,
            "summarize_board" => Operation::SummarizeBoard,
            _ => return Err(CoreError::InvalidInput),
        };
        let board_id = board.clone();
        let prepared = self.worker.call(move |store, model| {
            let settings = store.provider_settings()?;
            let consent = store.capture_consent()?;
            if settings.provider != IntelligenceKind::Ollama || !settings.local_only {
                return Err(CoreError::ProviderUnavailable);
            }
            if consent.paused {
                return Err(CoreError::ConsentRequired);
            }
            let question = matches!(operation, Operation::AnswerQuestion).then_some(question);
            let query = question.as_deref().unwrap_or("");
            let vector = model
                .as_ref()
                .filter(|_| !query.is_empty() && query.len() <= 4096)
                .and_then(|model| model.embed_query(query).ok());
            let candidates = store
                .board_excerpts(&board_id, query, vector.as_deref())?
                .into_iter()
                .map(|source| Candidate {
                    provider: source.provider,
                    excluded: source.excluded,
                    source: SourceWindow {
                        message_id: source.span.message_id,
                        revision: source.span.revision,
                        start_offset: source.span.start_offset,
                        role: source.role,
                        text: source.quote,
                    },
                })
                .collect();
            prepare(
                GenerationRequest {
                    id: uuid::Uuid::new_v4().to_string(),
                    operation,
                    schema_version: 1,
                    provider: settings.provider,
                    model: settings.model,
                    sources: Vec::new(),
                    question,
                    consent_generation: consent.generation,
                },
                candidates,
            )
        })?;
        let preview = json(prepared.preview())?;
        *self
            .pending_analysis
            .lock()
            .map_err(|_| CoreError::Storage)? = Some((board, prepared));
        Ok(preview)
    }

    pub fn discard_board_analysis(&self) -> Result<()> {
        self.pending_analysis
            .lock()
            .map_err(|_| CoreError::Storage)?
            .take();
        Ok(())
    }

    pub fn cancel_board_analysis(&self) -> Result<()> {
        self.signal_intelligence_cancel(None)
    }

    pub fn approve_board_analysis(&self, fingerprint: String) -> Result<String> {
        let (board, prepared) = self
            .pending_analysis
            .lock()
            .map_err(|_| CoreError::Storage)?
            .take()
            .ok_or(CoreError::ConsentRequired)?;
        let generation = self
            .worker
            .call(|store, _| Ok(store.capture_consent()?.generation))?;
        let request = prepared.approve(&fingerprint, generation, true, false)?;
        let id = request.id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = self
                .active_intelligence
                .lock()
                .map_err(|_| CoreError::Storage)?;
            if active.is_some() {
                return Err(CoreError::DatabaseInUse);
            }
            *active = Some((id, Arc::clone(&cancel)));
        }
        let result = self.execute_board_analysis(board, request, &cancel);
        *self
            .active_intelligence
            .lock()
            .map_err(|_| CoreError::Storage)? = None;
        result
    }
}

impl MnemoCore {
    fn execute_board_analysis(
        &self,
        board: String,
        request: GenerationRequest,
        cancel: &Arc<AtomicBool>,
    ) -> Result<String> {
        let work = request.clone();
        let target = board.clone();
        let registered = self
            .worker
            .call(move |store, _| store.register_intelligence(&target, &work))?;
        if let Registration::Cached(value) = registered {
            return Ok(value);
        }
        let provider = Ollama {
            model: request.model.clone(),
            local_only_confirmed: true,
        };
        let mut wait = Duration::from_millis(1020);
        loop {
            if cancel.load(Ordering::Acquire) {
                let id = request.id.clone();
                self.worker
                    .call(move |store, _| store.cancel_intelligence(&id))?;
                return Err(CoreError::Cancelled);
            }
            let (target, work) = (board.clone(), request.clone());
            let attempt = self
                .worker
                .call(move |store, _| store.begin_attempt(&target, &work, now()))?;
            let generated = provider.generate(&request, cancel);
            let tokens = generated
                .as_ref()
                .ok()
                .and_then(|value| value.reported_tokens);
            let result = match generated {
                Ok(response) if !cancel.load(Ordering::Acquire) => {
                    let (target, work) = (board.clone(), request.clone());
                    let token = Arc::clone(cancel);
                    self.worker.call(move |store, _| {
                        if token.load(Ordering::Acquire) {
                            return Err(CoreError::Cancelled);
                        }
                        finish(store, &target, &work, response.result)
                    })
                }
                Ok(_) => Err(CoreError::Cancelled),
                Err(error) => Err(error),
            };
            let ok = result.is_ok();
            let (outcome, retry) = match &result {
                Ok(_) => ("succeeded", false),
                Err(CoreError::Cancelled | CoreError::ConsentRequired | CoreError::NotFound) => {
                    ("cancelled", false)
                }
                Err(CoreError::PolicyBlocked | CoreError::RateLimited) => ("blocked", false),
                Err(CoreError::Transport | CoreError::Timeout | CoreError::InvalidInput) => {
                    ("failed", true)
                }
                Err(_) => ("failed", false),
            };
            let id = request.id.clone();
            let again = self.worker.call(move |store, _| {
                store.end_attempt(&id, &attempt, outcome, tokens, retry, now())
            })?;
            if ok || !again {
                return result;
            }
            std::thread::sleep(wait);
            wait += Duration::from_secs(1);
        }
    }
}

fn finish(
    store: &mut Store,
    board: &str,
    request: &GenerationRequest,
    value: serde_json::Value,
) -> Result<String> {
    match request.operation {
        Operation::AnswerQuestion => {
            let result = json(&answer(value, &request.sources)?)?;
            store.finish_intelligence(board, request, &result)?;
            Ok(result)
        }
        Operation::ExtractItems => {
            let items = validate_items(value, &request.sources)?;
            let result = json(&serde_json::json!({"count":items.len()}))?;
            store.finish_intelligence_with(board, request, &result, |db| {
                crate::extraction::persist_items(db, board, items)
            })?;
            Ok(result)
        }
        Operation::SummarizeBoard => {
            let summary: Summary =
                serde_json::from_value(value).map_err(|_| CoreError::InvalidInput)?;
            let result = json(&serde_json::json!({"count":summary.bullets.len()}))?;
            store.finish_intelligence_with(board, request, &result, |db| {
                save_summary_on(db, board, &request.model, summary.bullets, &request.sources)
            })?;
            Ok(result)
        }
        Operation::SuggestTitle => Err(CoreError::PolicyBlocked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{conversations::tests::turn, types::Provider};

    #[test]
    fn ask_board_retrieves_only_scoped_excerpts_and_rejects_forged_citations() {
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let id = store
            .create_conversation(Provider::Claude, "Scoped", &[turn("Before roadmap after")])
            .unwrap();
        let turn = store.conversation(&id).unwrap().messages.remove(0);
        let other = store
            .create_conversation(
                Provider::Chatgpt,
                "Other",
                &[crate::conversations::tests::turn("roadmap outside")],
            )
            .unwrap();
        let span = EvidenceSpan {
            message_id: turn.id.clone(),
            revision: 1,
            start_offset: 7,
            end_offset: 14,
        };
        store.pin_excerpt(&board, &span).unwrap();
        while let Some(job) = store.claim_index_job(0).unwrap() {
            store.index_keyword_job(&job).unwrap();
        }
        let result = store.board_excerpts(&board, "roadmap", None).unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].quote, "roadmap");
        assert_ne!(result[0].conversation_id, other);
        let source = SourceWindow {
            message_id: turn.id.clone(),
            revision: 1,
            start_offset: 7,
            role: "user".into(),
            text: "roadmap".into(),
        };
        let output = |quote: &str| serde_json::json!({"answer":"Fixture","evidence":[{"message_id":turn.id,"revision":1,"quote":quote}]});
        assert!(answer(output("Before"), std::slice::from_ref(&source)).is_err());
        assert_eq!(
            answer(output("roadmap"), &[source]).unwrap().evidence[0].start_offset,
            7
        );
    }
}
