use crate::boards::require_active_board;
use crate::intelligence::{
    GenerationRequest, Health, IntelligenceProvider, Operation, SourceWindow,
};
use crate::store::Store;
use crate::types::{now, CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::sync::atomic::{AtomicBool, Ordering};
use uuid::Uuid;

pub struct ExtractionJob {
    pub board_id: String,
    pub request: GenerationRequest,
}

impl Store {
    pub fn enqueue_extraction(
        &mut self,
        board: &str,
        message: &str,
        model: &str,
    ) -> Result<String> {
        let consent = self.capture_consent()?;
        if consent.paused || model.is_empty() || model.len() > 200 {
            return Err(CoreError::ConsentRequired);
        }
        let tx = self.db.transaction()?;
        require_active_board(&tx, board)?;
        let revision: u32 = tx.query_row(
            "SELECT m.revision FROM messages m JOIN board_conversations b ON b.conversation_id=m.conversation_id
             WHERE b.board_id=?1 AND m.id=?2 AND m.status='final'", params![board,message],|r| r.get(0),
        ).optional()?.ok_or(CoreError::NotFound)?;
        let id = Uuid::new_v4().to_string();
        tx.execute(
            "INSERT OR IGNORE INTO extraction_jobs(id,board_id,message_id,revision,model_id,consent_generation,state)
             VALUES(?1,?2,?3,?4,?5,?6,'pending')",params![id,board,message,revision,model,consent.generation],
        )?;
        let id = tx
            .query_row(
                "SELECT id FROM extraction_jobs WHERE board_id=?1 AND message_id=?2
             AND revision=?3 AND model_id=?4 AND consent_generation=?5",
                params![board, message, revision, model, consent.generation],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(CoreError::InvalidInput)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn claim_extraction(
        &mut self,
        provider: &impl IntelligenceProvider,
        timestamp: i64,
    ) -> Result<Option<ExtractionJob>> {
        let capabilities = provider.capabilities();
        if !capabilities.generation
            || !capabilities.local
            || !capabilities.tool_free
            || provider.health_check() != Health::Ready
        {
            return Ok(None);
        }
        let consent = self.capture_consent()?;
        if consent.paused {
            return Ok(None);
        }
        let kind = provider.discover().kind;
        let tx = self.db.transaction()?;
        let job = tx.query_row(
            "SELECT j.id,j.board_id,j.model_id,m.id,m.revision,m.role,substr(m.content,1,4096)
             FROM extraction_jobs j JOIN messages m ON m.id=j.message_id AND m.revision=j.revision
             JOIN boards b ON b.id=j.board_id AND b.archived_at IS NULL
             JOIN board_conversations bc ON bc.board_id=b.id AND bc.conversation_id=m.conversation_id
             WHERE j.state='pending' AND j.consent_generation=?1 AND j.next_attempt_at<=?2 AND m.status='final'
             ORDER BY j.next_attempt_at,j.rowid LIMIT 1",
            params![consent.generation,timestamp],|row| Ok(ExtractionJob {
                board_id: row.get(1)?,
                request: GenerationRequest {
                    id:row.get(0)?,operation:Operation::ExtractItems,schema_version:1,provider:kind,
                    model:row.get(2)?,sources:vec![SourceWindow {
                        message_id:row.get(3)?,revision:row.get(4)?,start_offset:0,role:row.get(5)?,text:row.get(6)?,
                    }],question:None,consent_generation:consent.generation,
                },
            }),
        ).optional()?;
        if let Some(job) = &job {
            tx.execute(
                "UPDATE extraction_jobs SET state='running' WHERE id=?1",
                [&job.request.id],
            )?;
        }
        tx.commit()?;
        Ok(job)
    }

    pub fn finish_extraction(
        &mut self,
        job: &ExtractionJob,
        cancel: &AtomicBool,
        write: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        let consent = self.capture_consent()?;
        if consent.paused
            || consent.generation != job.request.consent_generation
            || cancel.load(Ordering::Acquire)
        {
            return Err(CoreError::Cancelled);
        }
        let tx = self.db.transaction()?;
        let changed = tx.execute(
            "UPDATE extraction_jobs SET state='done' WHERE id=?1 AND state='running'
             AND EXISTS(SELECT 1 FROM messages m JOIN board_conversations bc ON bc.conversation_id=m.conversation_id
                      JOIN boards b ON b.id=bc.board_id WHERE m.id=extraction_jobs.message_id
                      AND m.revision=extraction_jobs.revision AND m.status='final'
                      AND b.id=extraction_jobs.board_id AND b.archived_at IS NULL)",
            [&job.request.id],
        )?;
        if changed == 0 {
            return Err(CoreError::NotFound);
        }
        write(&tx)?;
        if cancel.load(Ordering::Acquire) {
            return Err(CoreError::Cancelled);
        }
        tx.commit()?;
        Ok(())
    }

    pub fn cancel_extraction(&mut self, id: &str) -> Result<()> {
        self.db.execute("UPDATE extraction_jobs SET state='cancelled' WHERE id=?1 AND state IN ('pending','running')",[id])?;
        Ok(())
    }

    pub fn run_extraction(
        &mut self,
        provider: &impl IntelligenceProvider,
        cancel: &AtomicBool,
        validated_write: impl FnOnce(&Connection, &ExtractionJob, serde_json::Value) -> Result<()>,
    ) -> Result<bool> {
        let Some(job) = self.claim_extraction(provider, now())? else {
            return Ok(false);
        };
        let outcome = (|| {
            if cancel.load(Ordering::Acquire) {
                return Err(CoreError::Cancelled);
            }
            let limit = provider.capabilities().max_request_bytes.min(32 * 1024);
            if serde_json::to_vec(&job.request)
                .map_err(|_| CoreError::InvalidInput)?
                .len()
                > limit
            {
                return Err(CoreError::InvalidInput);
            }
            let response = provider.generate(&job.request, cancel)?;
            if response.provider != job.request.provider || response.model != job.request.model {
                return Err(CoreError::InvalidInput);
            }
            self.finish_extraction(&job, cancel, |db| {
                validated_write(db, &job, response.result)
            })
        })();
        if let Err(error) = outcome {
            if matches!(error, CoreError::Cancelled | CoreError::NotFound) {
                self.cancel_extraction(&job.request.id)?;
            } else {
                self.db.execute(
                    "UPDATE extraction_jobs SET attempts=attempts+1,
                     state=CASE WHEN attempts>=1 THEN 'failed' ELSE 'pending' END,
                     next_attempt_at=?2,error_code='extraction_failed' WHERE id=?1 AND state='running'",
                    params![job.request.id,now()+1_000],
                )?;
            }
            return Err(error);
        }
        Ok(true)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::intelligence::{Capabilities, Discovery, GenerationResponse, IntelligenceKind};
    use crate::store::tests::TestDirectory;
    use crate::types::Provider;

    pub struct Fixture(pub serde_json::Value);
    impl IntelligenceProvider for Fixture {
        fn discover(&self) -> Discovery {
            Discovery {
                kind: IntelligenceKind::Ollama,
                health: Health::Ready,
                version: None,
                binary: None,
            }
        }
        fn health_check(&self) -> Health {
            Health::Ready
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities {
                generation: true,
                local: true,
                tool_free: true,
                max_request_bytes: 32 * 1024,
            }
        }
        fn generate(
            &self,
            request: &GenerationRequest,
            _: &AtomicBool,
        ) -> Result<GenerationResponse> {
            Ok(GenerationResponse {
                result: self.0.clone(),
                provider: request.provider,
                model: request.model.clone(),
                reported_tokens: None,
            })
        }
    }

    #[test]
    fn extraction_recovers_claims_and_rejects_stale_or_cancelled_results() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.db()).unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let chat = store
            .create_conversation(Provider::Unknown, "Synthetic", &[turn("Old")])
            .unwrap();
        let message = store.conversation(&chat).unwrap().messages.remove(0).id;
        store.set_board_membership(&board, &chat, true).unwrap();
        store.set_capture_paused(false).unwrap();
        let id = store.enqueue_extraction(&board, &message, "test").unwrap();
        let provider = Fixture(serde_json::json!({"items":[]}));
        assert_eq!(
            store
                .claim_extraction(&provider, 0)
                .unwrap()
                .unwrap()
                .request
                .id,
            id
        );
        drop(store);

        let mut store = Store::open(&directory.db()).unwrap();
        let old = store.claim_extraction(&provider, 0).unwrap().unwrap();
        assert_eq!(old.request.id, id);
        store.edit_message(&message, &turn("New")).unwrap();
        assert!(matches!(
            store.finish_extraction(&old, &AtomicBool::new(false), |_| panic!()),
            Err(CoreError::NotFound)
        ));
        store.enqueue_extraction(&board, &message, "test").unwrap();
        let new = store.claim_extraction(&provider, 0).unwrap().unwrap();
        store.set_capture_paused(true).unwrap();
        assert!(matches!(
            store.finish_extraction(&new, &AtomicBool::new(false), |_| panic!()),
            Err(CoreError::Cancelled)
        ));
    }
}

use crate::evidence::link_source;
use crate::knowledge::link_item;
use crate::structured::{validate_items, ValidatedItem};
use crate::types::{hash, normalize};

impl Store {
    pub fn run_board_extraction(
        &mut self,
        provider: &impl IntelligenceProvider,
        cancel: &AtomicBool,
    ) -> Result<bool> {
        self.run_extraction(provider, cancel, |db, job, response| {
            let items = validate_items(response, &job.request.sources)?;
            persist_items(db, &job.board_id, items)
        })
    }
}

pub(crate) fn persist_items(db: &Connection, board: &str, items: Vec<ValidatedItem>) -> Result<()> {
    for item in items {
        let mut spans: Vec<_> = item
            .evidence
            .iter()
            .map(|source| {
                (
                    &source.message_id,
                    source.revision,
                    source.start_offset,
                    source.end_offset,
                )
            })
            .collect();
        spans.sort_unstable();
        spans.dedup();
        let key = serde_json::to_string(&(
            item.kind.key(),
            normalize(&item.title).to_lowercase(),
            spans,
        ))
        .map_err(|_| CoreError::InvalidInput)?;
        let fingerprint = hash(&key);
        let existing: Option<String> = db
            .query_row(
                "SELECT id FROM knowledge_items WHERE extraction_fingerprint=?1",
                [&fingerprint],
                |row| row.get(0),
            )
            .optional()?;
        let id = if let Some(existing) = existing {
            existing
        } else {
            let id = Uuid::new_v4().to_string();
            db.execute(
                "INSERT INTO knowledge_items(id,kind,title,body,origin,review_state,created_at,updated_at,intent,extraction_fingerprint)
                 VALUES(?1,?2,?3,?4,'extracted','suggested',?5,?5,?6,?7)",
                params![id,item.kind.key(),item.title,item.body,now(),item.intent.key(),fingerprint],
            )?;
            for span in &item.evidence {
                link_source(db, &id, span)?;
            }
            id
        };
        link_item(db, board, &id)?;
    }
    Ok(())
}

#[cfg(test)]
mod review_tests {
    use super::tests::Fixture;
    use super::*;
    use crate::{conversations::tests::turn, store::tests::TestDirectory, types::Provider};
    use serde_json::json;

    #[test]
    fn confirmed_or_rejected_extraction_is_never_overwritten_on_rerun() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let chat = store
            .create_conversation(Provider::Unknown, "Synthetic", &[turn("I will test it.")])
            .unwrap();
        let id = store.conversation(&chat).unwrap().messages.remove(0).id;
        store.set_board_membership(&board, &chat, true).unwrap();
        store.set_capture_paused(false).unwrap();
        let value = json!({"items":[{"kind":"task","title":"Fixture task","body":"Initial","intent":"user_commitment",
            "evidence":[{"message_id":id,"revision":1,"quote":"I will test it."}]}]});
        store.enqueue_extraction(&board, &id, "test-model").unwrap();
        assert!(store
            .run_board_extraction(&Fixture(value.clone()), &AtomicBool::new(false))
            .unwrap());
        let item = store.board_items(&board).unwrap().remove(0);
        assert_eq!(item.review_state, "suggested");
        assert!(item.task_state.is_none());
        store.review_item(&board, &item.id, true).unwrap();
        assert_eq!(store.board_tasks(&board, true).unwrap().len(), 1);
        store
            .edit_item(&board, &item.id, "Corrected", "User correction")
            .unwrap();
        store.review_item(&board, &item.id, false).unwrap();
        store.set_capture_paused(false).unwrap();
        store.enqueue_extraction(&board, &id, "test-model").unwrap();
        store
            .run_board_extraction(&Fixture(value), &AtomicBool::new(false))
            .unwrap();
        drop(store);
        let store = Store::open(&dir.db()).unwrap();
        let items = store.board_items(&board).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].body, "User correction");
        assert_eq!(items[0].review_state, "rejected");
    }
}

#[cfg(test)]
mod removal_tests {
    use super::tests::Fixture;
    use super::*;
    use crate::{conversations::tests::turn, knowledge::Kind, types::Provider};
    use serde_json::json;

    #[test]
    fn source_removal_erases_extracted_text_and_discards_claimed_work() {
        let mut store = Store::memory().unwrap();
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let chat = store
            .create_conversation(Provider::Claude, "Source", &[turn("I will finish it.")])
            .unwrap();
        let message = store.conversation(&chat).unwrap().messages.remove(0).id;
        store.set_board_membership(&board, &chat, true).unwrap();
        store.set_capture_paused(false).unwrap();
        let fixture = Fixture(
            json!({"items":[{"kind":"task","title":"Synthesized title","body":"Derived text",
            "intent":"user_commitment","evidence":[{"message_id":message,"revision":1,"quote":"I will finish it."}]}]}),
        );
        store
            .enqueue_extraction(&board, &message, "fixture")
            .unwrap();
        store
            .run_board_extraction(&fixture, &AtomicBool::new(false))
            .unwrap();
        let item = store.board_items(&board).unwrap().remove(0);
        store.review_item(&board, &item.id, true).unwrap();
        assert_eq!(
            store
                .search_board(&board, "Synthesized", None)
                .unwrap()
                .notes
                .len(),
            1
        );
        store
            .edit_item(&board, &item.id, "My edited card", "Corrected derivative")
            .unwrap();
        store
            .add_manual_item(&board, Kind::Note, "Independent note", "Retain this")
            .unwrap();
        store.edit_message(&message, &turn("Edited")).unwrap();
        assert!(store
            .search_board(&board, "edited card", None)
            .unwrap()
            .notes
            .is_empty());
        assert_eq!(store.board_items(&board).unwrap()[0].review_state, "stale");
        store
            .enqueue_extraction(&board, &message, "fixture")
            .unwrap();
        let old = store.claim_extraction(&fixture, now()).unwrap().unwrap();
        store.delete_conversation(&chat).unwrap();
        assert!(matches!(
            store.finish_extraction(&old, &AtomicBool::new(false), |_| panic!("stale commit")),
            Err(CoreError::NotFound)
        ));
        assert_eq!(
            store.board_items(&board).unwrap()[0].title,
            "Independent note"
        );
        for table in [
            "knowledge_sources",
            "extraction_jobs",
            "board_conversations",
            "board_pins",
        ] {
            assert_eq!(
                store
                    .db
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }
}
