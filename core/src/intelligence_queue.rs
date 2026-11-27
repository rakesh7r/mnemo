use crate::{
    boards::require_active_board,
    evidence::{resolve, EvidenceSpan},
    intelligence::{GenerationRequest, IntelligenceKind},
    store::Store,
    types::{hash, now, CoreError, Result},
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize)]
pub struct ProviderSettings {
    pub provider: IntelligenceKind,
    pub model: String,
    pub local_only: bool,
    pub daily_limit: u32,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        Self {
            provider: IntelligenceKind::Disabled,
            model: String::new(),
            local_only: false,
            daily_limit: 10,
        }
    }
}

#[derive(Serialize)]
pub struct JobSummary {
    pub id: String,
    pub operation: String,
    pub state: String,
    pub attempts: u32,
    pub created_at: i64,
    pub error_code: Option<String>,
}

pub enum Registration {
    Queued,
    Cached(String),
}

impl Store {
    pub fn provider_settings(&self) -> Result<ProviderSettings> {
        let stored = self
            .db
            .query_row(
                "SELECT provider,model,local_only,daily_limit FROM provider_settings WHERE id=1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        match stored {
            Some((provider, model, local_only, daily_limit)) => Ok(ProviderSettings {
                provider: serde_json::from_str(&provider).map_err(|_| CoreError::Storage)?,
                model,
                local_only,
                daily_limit,
            }),
            None => Ok(ProviderSettings::default()),
        }
    }

    pub fn save_provider_settings(&mut self, settings: &ProviderSettings) -> Result<()> {
        if !matches!(
            settings.provider,
            IntelligenceKind::Disabled | IntelligenceKind::Ollama
        ) || !(1..=100).contains(&settings.daily_limit)
            || settings.model.len() > 128
        {
            return Err(CoreError::PolicyBlocked);
        }
        let provider =
            serde_json::to_string(&settings.provider).map_err(|_| CoreError::InvalidInput)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO provider_settings VALUES(1,?1,?2,?3,?4)
                 ON CONFLICT(id) DO UPDATE SET provider=?1,model=?2,local_only=?3,daily_limit=?4",
            params![
                provider,
                settings.model,
                settings.local_only,
                settings.daily_limit
            ],
        )?;
        tx.execute("UPDATE intelligence_jobs SET state='cancelled' WHERE state IN ('queued','running','awaiting_consent')",[])?;
        tx.commit()?;
        Ok(())
    }

    pub fn register_intelligence(
        &mut self,
        board: &str,
        request: &GenerationRequest,
    ) -> Result<Registration> {
        self.check_generation(request)?;
        let tx = self.db.transaction()?;
        validate_sources(&tx, board, request)?;
        let mut fingerprinted = request.clone();
        fingerprinted.id.clear();
        fingerprinted.consent_generation = 0;
        fingerprinted
            .sources
            .sort_by(|a, b| a.message_id.cmp(&b.message_id));
        let fingerprint = hash(&format!(
            "redaction-v1:{}",
            serde_json::to_string(&fingerprinted).map_err(|_| CoreError::InvalidInput)?
        ));
        let cached:Option<String>=tx.query_row(
            "SELECT r.validated_json FROM intelligence_jobs j JOIN intelligence_results r ON r.job_id=j.id
             WHERE board_id=?1 AND input_fingerprint=?2 AND state='succeeded' ORDER BY j.created_at DESC LIMIT 1",
            params![board,fingerprint],|r|r.get(0),
        ).optional()?;
        if let Some(cached) = cached {
            return Ok(Registration::Cached(cached));
        }
        let timestamp = now();
        tx.execute(
            "INSERT INTO intelligence_jobs(id,board_id,operation,provider,model,input_fingerprint,schema_version,consent_generation,state,created_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'queued',?9)",
            params![request.id,board,wire_name(&request.operation)?,wire_name(&request.provider)?,request.model,fingerprint,
                    request.schema_version,request.consent_generation,timestamp],
        )?;
        tx.execute(
            "INSERT INTO consent_grants VALUES(?1,?2,?3)",
            params![request.id, timestamp, request.consent_generation],
        )?;
        for source in &request.sources {
            tx.execute(
                "INSERT INTO job_sources VALUES(?1,?2,?3,?4,?5)",
                params![
                    request.id,
                    source.message_id,
                    source.revision,
                    source.start_offset,
                    source.start_offset + source.text.chars().count()
                ],
            )?;
        }
        tx.commit()?;
        Ok(Registration::Queued)
    }

    pub(crate) fn check_generation(&self, request: &GenerationRequest) -> Result<()> {
        let consent = self.capture_consent()?;
        let provider = self.provider_settings()?;
        if consent.paused
            || request.consent_generation != consent.generation
            || provider.provider != request.provider
            || request.provider != IntelligenceKind::Ollama
            || request.model != provider.model
            || !provider.local_only
        {
            return Err(CoreError::ConsentRequired);
        }
        Ok(())
    }

    pub fn finish_intelligence(
        &mut self,
        board: &str,
        request: &GenerationRequest,
        result: &str,
    ) -> Result<()> {
        self.check_generation(request)?;
        if result.len() > 65_536 {
            return Err(CoreError::InvalidInput);
        }
        let tx = self.db.transaction()?;
        validate_sources(&tx, board, request)?;
        let changed=tx.execute("UPDATE intelligence_jobs SET state='succeeded',error_code=NULL WHERE id=?1 AND state='running'",[&request.id])?;
        if changed == 0 {
            return Err(CoreError::Cancelled);
        }
        tx.execute(
            "INSERT INTO intelligence_results VALUES(?1,?2,?3)",
            params![request.id, result, now()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn cancel_intelligence(&mut self, id: &str) -> Result<()> {
        self.db.execute(
            "UPDATE intelligence_jobs SET state='cancelled' WHERE id=?1
            AND state IN ('running','queued','awaiting_consent')",
            [id],
        )?;
        Ok(())
    }

    pub fn intelligence_queue(&self) -> Result<Vec<JobSummary>> {
        let mut query = self.db.prepare_cached(
            "SELECT id,operation,state,attempts,created_at,error_code FROM intelligence_jobs
             ORDER BY created_at DESC,id LIMIT 50",
        )?;
        let rows = query
            .query_map([], |r| {
                Ok(JobSummary {
                    id: r.get(0)?,
                    operation: r.get(1)?,
                    state: r.get(2)?,
                    attempts: r.get(3)?,
                    created_at: r.get(4)?,
                    error_code: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_intelligence_exclusion(&mut self, conversation: &str, excluded: bool) -> Result<()> {
        let tx = self.db.transaction()?;
        if excluded {
            tx.execute(
                "INSERT OR IGNORE INTO intelligence_exclusions VALUES(?1)",
                [conversation],
            )?;
            tx.execute("DELETE FROM intelligence_jobs WHERE id IN (
                SELECT js.job_id FROM job_sources js JOIN messages m ON m.id=js.message_id WHERE m.conversation_id=?1)",[conversation])?;
        } else {
            tx.execute(
                "DELETE FROM intelligence_exclusions WHERE conversation_id=?1",
                [conversation],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn validate_sources(
    db: &Connection,
    board: &str,
    request: &GenerationRequest,
) -> Result<()> {
    require_active_board(db, board)?;
    if request.sources.is_empty() || request.sources.len() > 12 {
        return Err(CoreError::InvalidInput);
    }
    for source in &request.sources {
        let end = source
            .start_offset
            .checked_add(source.text.chars().count())
            .ok_or(CoreError::InvalidInput)?;
        let span = EvidenceSpan {
            message_id: source.message_id.clone(),
            revision: source.revision,
            start_offset: source.start_offset,
            end_offset: end,
        };
        let allowed:bool=db.query_row(
            "SELECT EXISTS(
               SELECT 1 FROM messages m WHERE m.id=?1 AND m.revision=?2 AND m.status='final'
                 AND NOT EXISTS(SELECT 1 FROM intelligence_exclusions e WHERE e.conversation_id=m.conversation_id)
                 AND (EXISTS(SELECT 1 FROM board_conversations bc WHERE bc.board_id=?3 AND bc.conversation_id=m.conversation_id)
                   OR EXISTS(SELECT 1 FROM board_pins p WHERE p.board_id=?3 AND p.message_id=m.id
                     AND p.revision=m.revision AND p.start_offset<=?4 AND p.end_offset>=?5))
             )",params![source.message_id,source.revision,board,span.start_offset,span.end_offset],|r|r.get(0),
        )?;
        if !allowed || crate::secrets::redact(&source.text).1 || resolve(db, &span)? != source.text
        {
            return Err(CoreError::ConsentRequired);
        }
    }
    Ok(())
}

fn wire_name(value: &impl Serialize) -> Result<String> {
    let text = serde_json::to_value(value).map_err(|_| CoreError::InvalidInput)?;
    text.as_str()
        .map(str::to_owned)
        .ok_or(CoreError::InvalidInput)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        conversations::tests::turn, intelligence::SourceWindow, payload::tests::request,
        store::tests::TestDirectory, types::Provider,
    };

    pub fn fixture(store: &mut Store) -> (String, GenerationRequest) {
        let board = store.create_board("Fixture", "", "blue").unwrap();
        let chat = store
            .create_conversation(Provider::Claude, "Source", &[turn("Quoted fixture")])
            .unwrap();
        let message_id = store.conversation(&chat).unwrap().messages.remove(0).id;
        store.set_board_membership(&board, &chat, true).unwrap();
        store
            .save_provider_settings(&ProviderSettings {
                provider: IntelligenceKind::Ollama,
                model: "fixture".into(),
                local_only: true,
                daily_limit: 10,
            })
            .unwrap();
        let generation = store.set_capture_paused(false).unwrap().generation;
        let mut request = request(IntelligenceKind::Ollama);
        request.id = uuid::Uuid::new_v4().to_string();
        request.consent_generation = generation;
        request.sources = vec![SourceWindow {
            message_id,
            revision: 1,
            start_offset: 0,
            role: "user".into(),
            text: "Quoted fixture".into(),
        }];
        (board, request)
    }

    #[test]
    fn intelligence_queue_survives_restart_caches_and_rejects_stale_results() {
        let dir = TestDirectory::new();
        let mut store = Store::open(&dir.db()).unwrap();
        let (board, mut request) = fixture(&mut store);
        assert!(matches!(
            store.register_intelligence(&board, &request).unwrap(),
            Registration::Queued
        ));
        drop(store);
        let mut store = Store::open(&dir.db()).unwrap();
        assert_eq!(
            store.intelligence_queue().unwrap()[0].state,
            "awaiting_consent"
        );
        request.id = uuid::Uuid::new_v4().to_string();
        store.register_intelligence(&board, &request).unwrap();
        store
            .db
            .execute(
                "UPDATE intelligence_jobs SET state='running' WHERE id=?1",
                [&request.id],
            )
            .unwrap();
        store
            .finish_intelligence(&board, &request, "{\"answer\":\"fixture\"}")
            .unwrap();
        request.id = uuid::Uuid::new_v4().to_string();
        assert!(matches!(
            store.register_intelligence(&board, &request).unwrap(),
            Registration::Cached(_)
        ));
        store
            .edit_message(&request.sources[0].message_id, &turn("Changed"))
            .unwrap();
        assert!(store.register_intelligence(&board, &request).is_err());
        assert!(store.finish_intelligence(&board, &request, "{}").is_err());
        assert!(store.intelligence_queue().unwrap().is_empty());
    }
}
