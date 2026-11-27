use crate::store::Store;
use crate::types::{CoreError, Result};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

pub struct IndexJob {
    pub id: String,
    pub message_id: String,
    pub revision: u32,
    pub content: String,
}

pub(crate) fn queue_if_final(db: &Connection, message_id: &str) -> Result<()> {
    db.execute(
        "DELETE FROM index_jobs WHERE message_id = ?1 AND NOT EXISTS (
            SELECT 1 FROM messages m WHERE m.id = ?1 AND m.status = 'final'
            AND m.revision = index_jobs.revision
         )",
        [message_id],
    )?;
    db.execute(
        "INSERT OR IGNORE INTO index_jobs(id, message_id, revision, state)
         SELECT ?2, id, revision, 'pending' FROM messages WHERE id = ?1 AND status = 'final'",
        params![message_id, Uuid::new_v4().to_string()],
    )?;
    Ok(())
}

impl Store {
    pub fn claim_index_job(&mut self, timestamp: i64) -> Result<Option<IndexJob>> {
        self.claim_job(timestamp, "pending", "running")
    }

    pub(crate) fn claim_embedding_job(&mut self, timestamp: i64) -> Result<Option<IndexJob>> {
        self.claim_job(timestamp, "waiting_model", "embedding")
    }

    fn claim_job(
        &mut self,
        timestamp: i64,
        pending: &str,
        active: &str,
    ) -> Result<Option<IndexJob>> {
        let tx = self.db.transaction()?;
        let job = tx
            .query_row(
                "SELECT j.id, j.message_id, j.revision, m.content FROM index_jobs j
             JOIN messages m ON m.id = j.message_id AND m.revision = j.revision
             WHERE j.state = ?2 AND j.next_attempt_at <= ?1 AND m.status = 'final'
             ORDER BY j.next_attempt_at, m.captured_at, j.id LIMIT 1",
                params![timestamp, pending],
                |row| {
                    Ok(IndexJob {
                        id: row.get(0)?,
                        message_id: row.get(1)?,
                        revision: row.get(2)?,
                        content: row.get(3)?,
                    })
                },
            )
            .optional()?;
        if let Some(job) = &job {
            tx.execute(
                "UPDATE index_jobs SET state = ?2 WHERE id = ?1",
                params![job.id, active],
            )?;
        }
        tx.commit()?;
        Ok(job)
    }

    pub fn finish_index_job(
        &mut self,
        job: &IndexJob,
        write: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        self.finish_job(job, "running", write)
    }

    pub(crate) fn finish_embedding_job(
        &mut self,
        job: &IndexJob,
        write: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        self.finish_job(job, "embedding", write)
    }

    fn finish_job(
        &mut self,
        job: &IndexJob,
        active: &str,
        write: impl FnOnce(&Connection) -> Result<()>,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        let changed = tx.execute(
            "UPDATE index_jobs SET state = 'done', error_code = NULL WHERE id = ?1
             AND message_id = ?2 AND revision = ?3 AND state = ?4
             AND EXISTS (SELECT 1 FROM messages WHERE id = ?2 AND revision = ?3 AND status = 'final')",
            params![job.id, job.message_id, job.revision, active],
        )?;
        if changed != 1 {
            return Err(CoreError::NotFound);
        }
        write(&tx)?;
        tx.commit()?;
        Ok(())
    }

    pub fn retry_index_job(&mut self, job: &IndexJob, timestamp: i64) -> Result<()> {
        self.db.execute(
            "UPDATE index_jobs SET attempts = attempts + 1, error_code = 'index_failed',
             state = CASE WHEN attempts >= 2 THEN 'failed'
                          WHEN state = 'embedding' THEN 'waiting_model' ELSE 'pending' END,
             next_attempt_at = ?2 + (1000 << min(attempts, 2))
             WHERE id = ?1 AND state IN ('running', 'embedding')",
            params![job.id, timestamp],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::store::tests::TestDirectory;
    use crate::types::Provider;

    #[test]
    fn queue_recovers_interrupted_work_and_rejects_stale_writes() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.db()).unwrap();
        let id = store
            .create_conversation(Provider::Gemini, "Fixture", &[turn("Old")])
            .unwrap();
        let old = store.claim_index_job(0).unwrap().unwrap();
        assert!(store.claim_index_job(0).unwrap().is_none());
        drop(store);

        let mut store = Store::open(&directory.db()).unwrap();
        assert_eq!(store.claim_index_job(0).unwrap().unwrap().id, old.id);
        store.edit_message(&old.message_id, &turn("New")).unwrap();
        assert!(matches!(
            store.finish_index_job(&old, |_| panic!("stale job ran")),
            Err(CoreError::NotFound)
        ));
        let new = store.claim_index_job(0).unwrap().unwrap();
        assert_eq!(new.revision, 2);
        assert_eq!(new.content, "New");
        store.retry_index_job(&new, 0).unwrap();
        assert!(store.claim_index_job(999).unwrap().is_none());
        let new = store.claim_index_job(1000).unwrap().unwrap();
        store.finish_index_job(&new, |_| Ok(())).unwrap();
        store.delete_conversation(&id).unwrap();
        assert!(store.claim_index_job(1001).unwrap().is_none());
    }
}
