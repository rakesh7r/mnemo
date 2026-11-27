use crate::store::Store;
use crate::types::{CoreError, Provider, Result, Source};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize)]
pub struct CaptureConsent {
    pub generation: u64,
    pub paused: bool,
    pub sources: BTreeMap<String, String>,
}

impl Default for CaptureConsent {
    fn default() -> Self {
        Self {
            generation: 0,
            paused: true,
            sources: BTreeMap::new(),
        }
    }
}

impl Store {
    pub fn capture_consent(&self) -> Result<CaptureConsent> {
        let value: Option<String> = self
            .db
            .query_row(
                "SELECT value FROM settings WHERE key = 'capture_consent'",
                [],
                |row| row.get(0),
            )
            .optional()?;
        value
            .map(|json| serde_json::from_str(&json).map_err(|_| CoreError::Storage))
            .transpose()
            .map(|consent| consent.unwrap_or_default())
    }

    pub fn set_capture_paused(&mut self, paused: bool) -> Result<CaptureConsent> {
        self.update_capture_consent(|consent| consent.paused = paused)
    }

    pub fn set_capture_source(
        &mut self,
        provider: Provider,
        source: Option<Source>,
    ) -> Result<CaptureConsent> {
        if provider == Provider::Unknown
            || source.is_some_and(|source| !matches!(source, Source::Native | Source::Browser))
        {
            return Err(CoreError::InvalidInput);
        }
        self.update_capture_consent(|consent| match source {
            Some(source) => {
                consent
                    .sources
                    .insert(provider.key().into(), source.key().into());
            }
            None => {
                consent.sources.remove(provider.key());
            }
        })
    }

    fn update_capture_consent(
        &mut self,
        update: impl FnOnce(&mut CaptureConsent),
    ) -> Result<CaptureConsent> {
        let mut consent = self.capture_consent()?;
        update(&mut consent);
        consent.generation = consent
            .generation
            .checked_add(1)
            .ok_or(CoreError::Storage)?;
        let tx = self.db.transaction()?;
        save_capture_consent_on(&tx, &consent)?;
        tx.execute(
            "UPDATE intelligence_jobs SET state='cancelled'
            WHERE state IN ('running','queued','awaiting_consent') AND consent_generation!=?1",
            [consent.generation],
        )?;
        tx.commit()?;
        Ok(consent)
    }

    pub(crate) fn reset_capture_consent(&mut self, generation: u64) -> Result<()> {
        save_capture_consent_on(
            &self.db,
            &CaptureConsent {
                generation,
                ..CaptureConsent::default()
            },
        )
    }

    pub fn capture_snapshot(&mut self, payload: &[u8], generation: u64) -> Result<String> {
        let consent = self.capture_consent()?;
        if consent.paused || generation != consent.generation {
            return Err(CoreError::ConsentRequired);
        }
        let event = crate::capture::decode_capture(payload)?;
        if !consent
            .sources
            .get(event.provider.key())
            .is_some_and(|source| source == event.source_kind.key())
        {
            return Err(CoreError::ConsentRequired);
        }
        self.reconcile_snapshot(event)
    }
}

pub(crate) fn save_capture_consent_on(
    db: &rusqlite::Connection,
    consent: &CaptureConsent,
) -> Result<()> {
    let json = serde_json::to_string(consent).map_err(|_| CoreError::Storage)?;
    db.execute(
        "INSERT INTO settings(key,value) VALUES('capture_consent',?1)
        ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![json],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::tests::snapshot;
    use crate::store::tests::TestDirectory;

    #[test]
    fn consent_and_pause_reject_in_flight_capture() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.db()).unwrap();
        let bytes = serde_json::to_vec(&snapshot()).unwrap();
        let rejected = |result| assert!(matches!(result, Err(CoreError::ConsentRequired)));
        rejected(store.capture_snapshot(&bytes, 0));

        let selected = store
            .set_capture_source(Provider::Chatgpt, Some(Source::Browser))
            .unwrap();
        rejected(store.capture_snapshot(&bytes, selected.generation));
        let active = store.set_capture_paused(false).unwrap();
        rejected(store.capture_snapshot(&bytes, selected.generation));
        let id = store.capture_snapshot(&bytes, active.generation).unwrap();

        let paused = store.set_capture_paused(true).unwrap();
        rejected(store.capture_snapshot(&bytes, active.generation));
        rejected(store.capture_snapshot(&bytes, paused.generation));
        drop(store);

        let mut store = Store::open(&directory.db()).unwrap();
        assert!(store.capture_consent().unwrap().paused);
        let resumed = store.set_capture_paused(false).unwrap();
        rejected(store.capture_snapshot(&bytes, active.generation));
        let switched = store
            .set_capture_source(Provider::Chatgpt, Some(Source::Native))
            .unwrap();
        rejected(store.capture_snapshot(&bytes, resumed.generation));
        rejected(store.capture_snapshot(&bytes, switched.generation));
        assert_eq!(store.conversation(&id).unwrap().messages.len(), 1);
    }
}
