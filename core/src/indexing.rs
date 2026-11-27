use crate::chunking::tokenizer_chunks;
use crate::embeddings::{EmbeddingModel, MODEL_ID};
use crate::index_queue::IndexJob;
use crate::search::insert_search_chunk;
use crate::store::Store;
use crate::types::{now, CoreError, Result};
use crate::vectors::write_vector;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokenizers::Tokenizer;

type Work = Box<dyn FnOnce(&mut Store, &mut Option<EmbeddingModel>) + Send>;

pub struct IndexWorker {
    sender: mpsc::Sender<Work>,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl IndexWorker {
    pub fn start(db_path: PathBuf) -> Result<Self> {
        let (sender, receiver) = mpsc::channel::<Work>();
        let (ready_sender, ready_receiver) = mpsc::sync_channel(1);
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&shutdown);
        let thread = thread::Builder::new()
            .name("mnemo-database".into())
            .spawn(move || {
                let (_lock, mut store) = match lock_database(&db_path)
                    .and_then(|lock| Store::open(&db_path).map(|store| (lock, store)))
                {
                    Ok(opened) => opened,
                    Err(error) => {
                        let _ = ready_sender.send(Err(error));
                        return;
                    }
                };
                let _ = ready_sender.send(Ok(()));
                let mut model = None;
                let mut refresh_suggestions_at = None;
                while !stop.load(Ordering::Acquire) {
                    let work = match receiver.try_recv() {
                        Ok(work) => Some(work),
                        Err(mpsc::TryRecvError::Disconnected) => break,
                        Err(mpsc::TryRecvError::Empty) => None,
                    };
                    if let Some(work) = work {
                        work(&mut store, &mut model);
                    }
                    if let Ok(Some(job)) = store.claim_index_job(now()) {
                        if store.index_keyword_job(&job).is_err() {
                            let _ = store.retry_index_job(&job, now());
                        }
                        continue;
                    }
                    if let Some(model) = &model {
                        if let Ok(Some(job)) = store.claim_embedding_job(now()) {
                            let result = index_embedding(
                                &mut store,
                                &job,
                                &model.tokenizer,
                                &stop,
                                |batch| model.embed(batch),
                            );
                            if result.is_ok() {
                                refresh_suggestions_at = Some(now().saturating_add(2_000));
                            } else if !stop.load(Ordering::Acquire) {
                                let _ = store.retry_index_job(&job, now());
                            }
                            continue;
                        }
                    }
                    if refresh_suggestions_at.is_some_and(|time| time <= now()) {
                        refresh_suggestions_at = None;
                        let _ =
                            store.refresh_board_suggestions(crate::suggestions::BOARD_SIMILARITY);
                    }
                    match receiver.recv_timeout(Duration::from_millis(250)) {
                        Ok(work) => work(&mut store, &mut model),
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|_| CoreError::Storage)?;
        ready_receiver.recv().map_err(|_| CoreError::Storage)??;
        Ok(Self {
            sender,
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn call<T: Send + 'static>(
        &self,
        run: impl FnOnce(&mut Store, &mut Option<EmbeddingModel>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (send, receive) = mpsc::sync_channel(1);
        self.sender
            .send(Box::new(move |store, model| {
                let _ = send.send(run(store, model));
            }))
            .map_err(|_| CoreError::Storage)?;
        receive.recv().map_err(|_| CoreError::Storage)?
    }
}

impl Drop for IndexWorker {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        let _ = self.sender.send(Box::new(|_, _| {}));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock_database(path: &Path) -> Result<File> {
    let directory = crate::store::ensure_private_parent(path)?;
    let filename = path.file_name().ok_or(CoreError::InvalidInput)?;
    let mut name = filename.to_os_string();
    name.push(".lock");
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(directory.join(name))
        .map_err(|_| CoreError::Storage)?;
    let metadata = file.metadata().map_err(|_| CoreError::Storage)?;
    if !metadata.is_file()
        || metadata.uid() != crate::browser_bridge::owner_uid()
        || metadata.mode() & 0o077 != 0
    {
        return Err(CoreError::Storage);
    }
    // The file descriptor remains alive in the worker and releases the advisory lock on drop.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(CoreError::DatabaseInUse);
    }
    Ok(file)
}

fn index_embedding(
    store: &mut Store,
    job: &IndexJob,
    tokenizer: &Tokenizer,
    stop: &AtomicBool,
    embed: impl Fn(&[&str]) -> Result<Vec<Vec<f32>>>,
) -> Result<()> {
    let chunks = tokenizer_chunks(&job.content, tokenizer)?;
    let mut vectors = Vec::with_capacity(chunks.len());
    for batch in chunks.chunks(16) {
        if stop.load(Ordering::Acquire) {
            return Err(CoreError::Cancelled);
        }
        let batch: Vec<_> = batch.iter().map(|chunk| chunk.text).collect();
        let result = embed(&batch)?;
        if result.len() != batch.len() {
            return Err(CoreError::ModelIntegrity);
        }
        vectors.extend(result);
    }
    if stop.load(Ordering::Acquire) {
        return Err(CoreError::Cancelled);
    }
    store.finish_embedding_job(job, |db| {
        let title: String = db.query_row(
            "SELECT c.title FROM conversations c JOIN messages m ON m.conversation_id = c.id
             WHERE m.id = ?1",
            [&job.message_id],
            |row| row.get(0),
        )?;
        db.execute(
            "DELETE FROM chunks WHERE message_id = ?1",
            [&job.message_id],
        )?;
        for (index, (chunk, vector)) in chunks.iter().zip(vectors).enumerate() {
            insert_search_chunk(
                db,
                job,
                index,
                MODEL_ID,
                chunk.start_offset,
                chunk.end_offset,
                chunk.text,
                &title,
            )?;
            write_vector(db, db.last_insert_rowid(), &vector)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversations::tests::turn;
    use crate::store::tests::TestDirectory;
    use crate::types::Provider;
    use tokenizers::{models::wordpiece::WordPiece, pre_tokenizers::bert::BertPreTokenizer};

    #[test]
    fn worker_has_exclusive_ownership_and_releases_lock_on_shutdown() {
        let directory = TestDirectory::new();
        let worker = IndexWorker::start(directory.db()).unwrap();
        assert!(matches!(
            IndexWorker::start(directory.db()),
            Err(CoreError::DatabaseInUse)
        ));
        drop(worker);
        assert!(IndexWorker::start(directory.db()).is_ok());
    }

    #[test]
    fn indexing_preserves_keywords_and_recovers_cancelled_embedding_batch() {
        let directory = TestDirectory::new();
        let mut store = Store::open(&directory.db()).unwrap();
        let id = store
            .create_conversation(Provider::Unknown, "Fixture", &[turn("compiler help")])
            .unwrap();
        let keyword_job = store.claim_index_job(0).unwrap().unwrap();
        store.index_keyword_job(&keyword_job).unwrap();
        let job = store.claim_embedding_job(0).unwrap().unwrap();
        let mut tokenizer = Tokenizer::new(
            WordPiece::builder()
                .vocab([("[UNK]".to_owned(), 0)])
                .build()
                .unwrap(),
        );
        tokenizer.with_pre_tokenizer(Some(BertPreTokenizer));
        assert!(matches!(
            index_embedding(
                &mut store,
                &job,
                &tokenizer,
                &AtomicBool::new(true),
                |_| panic!("cancelled job invoked the model")
            ),
            Err(CoreError::Cancelled)
        ));
        assert_eq!(store.search_keywords("compiler", 0, 20).unwrap().len(), 1);
        drop(store);

        let mut store = Store::open(&directory.db()).unwrap();
        let job = store.claim_embedding_job(0).unwrap().unwrap();
        let mut vector = vec![0.0; crate::vectors::DIMENSIONS];
        vector[0] = 1.0;
        index_embedding(
            &mut store,
            &job,
            &tokenizer,
            &AtomicBool::new(false),
            |texts| Ok(vec![vector.clone(); texts.len()]),
        )
        .unwrap();
        assert_eq!(
            store.search_keywords("compiler", 0, 20).unwrap()[0].conversation_id,
            id
        );
        assert_eq!(store.nearest_vectors(&vector, 5).unwrap().len(), 1);
        assert!(store.claim_embedding_job(0).unwrap().is_none());
    }
}
