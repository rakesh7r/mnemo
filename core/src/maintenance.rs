use crate::index_queue::queue_if_final;
use crate::store::Store;
use crate::types::{CoreError, Result};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

impl Store {
    pub fn reindex(&mut self) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM chunks", [])?;
        tx.execute("DELETE FROM index_jobs", [])?;
        let ids = {
            let mut query = tx.prepare("SELECT id FROM messages WHERE status = 'final'")?;
            let rows = query
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            rows
        };
        for id in ids {
            queue_if_final(&tx, &id)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn compact(&mut self) -> Result<()> {
        self.db.execute_batch("VACUUM")?;
        self.checkpoint()
    }

    pub fn delete_all(&mut self) -> Result<()> {
        let generation = self
            .capture_consent()?
            .generation
            .checked_add(1)
            .ok_or(CoreError::Storage)?;
        let path = self
            .db
            .path()
            .filter(|path| !path.is_empty())
            .map(PathBuf::from);
        let Some(path) = path else {
            let mut replacement = Store::memory()?;
            replacement.reset_capture_consent(generation)?;
            *self = replacement;
            return Ok(());
        };

        let staged = TemporaryDatabase(path.with_file_name(format!(".reset-{}", Uuid::new_v4())));
        let mut replacement = Store::open(&staged.0)?;
        replacement.reset_capture_consent(generation)?;
        replacement.checkpoint()?;
        drop(replacement);

        self.checkpoint()?;
        let old = std::mem::replace(self, Store::memory()?);
        drop(old);
        let swap = (|| -> Result<()> {
            remove_if_present(&sidecar(&path, "-wal"))?;
            remove_if_present(&sidecar(&path, "-shm"))?;
            fs::rename(&staged.0, &path).map_err(|_| CoreError::Storage)
        })();
        *self = Store::open(&path)?;
        swap
    }

    fn checkpoint(&self) -> Result<()> {
        let busy: i64 = self
            .db
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| row.get(0))?;
        if busy == 0 {
            Ok(())
        } else {
            Err(CoreError::Storage)
        }
    }
}

struct TemporaryDatabase(PathBuf);

impl Drop for TemporaryDatabase {
    fn drop(&mut self) {
        let _ = remove_if_present(&self.0);
        let _ = remove_if_present(&sidecar(&self.0, "-wal"));
        let _ = remove_if_present(&sidecar(&self.0, "-shm"));
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(CoreError::Storage),
    }
}

#[cfg(test)]
mod tests {
    use crate::conversations::tests::turn;
    use crate::store::tests::TestDirectory;
    use crate::store::Store;
    use crate::types::{CoreError, Provider, Source};

    #[test]
    fn reindex_and_reset_discard_stale_jobs_and_all_local_records() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.db()).unwrap();
        let id = store
            .create_conversation(Provider::Claude, "Fixture", &[turn("fixture keyword")])
            .unwrap();
        let old = store.claim_index_job(0).unwrap().unwrap();
        store.reindex().unwrap();
        let fresh = store.claim_index_job(0).unwrap().unwrap();
        assert_ne!(fresh.id, old.id);
        assert!(matches!(
            store.index_keyword_job(&old),
            Err(CoreError::NotFound)
        ));
        store.index_keyword_job(&fresh).unwrap();
        assert_eq!(store.search_keywords("keyword", 0, 20).unwrap().len(), 1);
        let stale = store.claim_embedding_job(0).unwrap().unwrap();
        store
            .set_capture_source(Provider::Claude, Some(Source::Browser))
            .unwrap();
        let prior = store.set_capture_paused(false).unwrap().generation;

        store.delete_all().unwrap();
        assert!(store.conversation(&id).is_err());
        assert!(store.search_keywords("keyword", 0, 20).unwrap().is_empty());
        assert!(matches!(
            store.finish_embedding_job(&stale, |_| panic!("stale job committed")),
            Err(CoreError::NotFound)
        ));
        for query in [
            "SELECT count(*) FROM conversations",
            "SELECT count(*) FROM messages",
            "SELECT count(*) FROM chunks",
            "SELECT count(*) FROM capture_aliases",
            "SELECT count(*) FROM chunk_fts",
            "SELECT count(*) FROM chunk_vectors",
            "SELECT count(*) FROM index_jobs",
        ] {
            assert_eq!(
                store
                    .db
                    .query_row(query, [], |row| row.get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
        drop(store);
        let store = Store::open(&directory.db()).unwrap();
        let consent = store.capture_consent().unwrap();
        assert!(consent.paused);
        assert!(consent.sources.is_empty());
        assert!(consent.generation > prior);
    }
}
