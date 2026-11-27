use crate::embeddings::EmbeddingModel;
use crate::indexing::IndexWorker;
use crate::search::SearchFilter;
use crate::types::{CoreError, Provider, Result, Source};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

#[derive(uniffi::Object)]
pub struct MnemoCore {
    pub(crate) worker: IndexWorker,
    pub(crate) pending_analysis: Mutex<Option<(String, crate::payload::Prepared)>>,
    pub(crate) active_intelligence: Mutex<Option<(String, Arc<AtomicBool>)>>,
    import_cancel: Mutex<Option<Arc<AtomicBool>>>,
}

#[uniffi::export]
impl MnemoCore {
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            worker: IndexWorker::start(PathBuf::from(path))?,
            import_cancel: Mutex::new(None),
            active_intelligence: Mutex::new(None),
            pending_analysis: Mutex::new(None),
        }))
    }

    pub fn insert_snapshot(&self, json: String) -> Result<String> {
        self.worker
            .call(move |store, _| store.ingest_snapshot(json.as_bytes()))
    }

    pub fn start_browser_bridge(self: Arc<Self>, directory: String) -> Result<Arc<BrowserServer>> {
        Ok(Arc::new(BrowserServer {
            _bridge: crate::browser_bridge::BrowserBridge::start(&PathBuf::from(directory), self)?,
        }))
    }

    pub fn capture_snapshot(&self, payload: String, generation: u64) -> Result<String> {
        self.worker
            .call(move |store, _| store.capture_snapshot(payload.as_bytes(), generation))
    }

    pub fn capture_consent(&self) -> Result<String> {
        self.worker.call(|store, _| json(&store.capture_consent()?))
    }

    pub fn set_capture_paused(&self, paused: bool) -> Result<String> {
        if paused {
            self.signal_intelligence_cancel(None)?;
        }
        self.worker
            .call(move |store, _| json(&store.set_capture_paused(paused)?))
    }

    pub fn set_capture_source(&self, provider: String, source: Option<String>) -> Result<String> {
        let provider = parse_provider(&provider)?;
        let source = match source.as_deref() {
            None => None,
            Some("native") => Some(Source::Native),
            Some("browser") => Some(Source::Browser),
            _ => return Err(CoreError::InvalidInput),
        };
        self.worker
            .call(move |store, _| json(&store.set_capture_source(provider, source)?))
    }

    pub fn preview_import(&self, path: String) -> Result<String> {
        json(crate::import::ImportPlan::read(&PathBuf::from(path))?.preview())
    }

    pub fn import_conversations(&self, path: String, fingerprint: String) -> Result<u32> {
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = self.import_cancel.lock().map_err(|_| CoreError::Storage)?;
            if active.is_some() {
                return Err(CoreError::InvalidInput);
            }
            *active = Some(Arc::clone(&cancel));
        }
        let result = crate::import::ImportPlan::read(&PathBuf::from(path)).and_then(|plan| {
            self.worker
                .call(move |store, _| plan.commit(store, &fingerprint, &cancel))
        });
        *self.import_cancel.lock().map_err(|_| CoreError::Storage)? = None;
        result
    }

    pub fn cancel_import(&self) -> Result<()> {
        if let Some(cancel) = self
            .import_cancel
            .lock()
            .map_err(|_| CoreError::Storage)?
            .as_ref()
        {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    }

    pub fn paste_conversation(
        &self,
        provider: String,
        title: String,
        user: String,
        assistant: String,
    ) -> Result<String> {
        let provider = parse_provider(&provider)?;
        self.worker
            .call(move |store, _| store.paste_conversation(provider, title, user, assistant))
    }

    pub fn search(
        &self,
        text: String,
        provider: Option<String>,
        from: Option<i64>,
        before: Option<i64>,
        offset: u32,
    ) -> Result<String> {
        self.search_by_source(text, provider, None, from, before, offset)
    }

    pub fn search_by_source(
        &self,
        text: String,
        provider: Option<String>,
        source: Option<String>,
        from: Option<i64>,
        before: Option<i64>,
        offset: u32,
    ) -> Result<String> {
        let source = source
            .as_deref()
            .map(|source| match source {
                "native" => Ok(Source::Native),
                "browser" => Ok(Source::Browser),
                "import" => Ok(Source::Import),
                "manual" => Ok(Source::Manual),
                "codex_cli" => Ok(Source::CodexCli),
                "claude_code_cli" => Ok(Source::ClaudeCodeCli),
                _ => Err(CoreError::InvalidInput),
            })
            .transpose()?;
        let provider = provider.as_deref().map(parse_provider).transpose()?;
        self.worker.call(move |store, model| {
            let vector = model
                .as_ref()
                .filter(|_| !text.trim().is_empty() && text.len() <= 4096)
                .and_then(|model| model.embed_query(&text).ok());
            let filter = SearchFilter {
                provider,
                from,
                before,
                board: None,
                source,
            };
            let results = store.search(&text, vector.as_deref(), &filter, offset, 20)?;
            json(&SearchResponse {
                mode: if vector.is_some() {
                    "hybrid"
                } else {
                    "keyword_only"
                },
                results,
            })
        })
    }

    pub fn conversation(&self, id: String) -> Result<String> {
        self.worker
            .call(move |store, _| json(&store.conversation(&id)?))
    }

    pub fn delete_conversation(&self, id: String) -> Result<()> {
        self.signal_intelligence_cancel(None)?;
        self.worker
            .call(move |store, _| store.delete_conversation(&id))
    }

    pub fn reindex(&self) -> Result<()> {
        self.worker.call(|store, _| store.reindex())
    }

    pub fn compact(&self) -> Result<()> {
        self.worker.call(|store, _| store.compact())
    }

    pub fn delete_all(&self) -> Result<String> {
        self.signal_intelligence_cancel(None)?;
        self.cancel_import()?;
        self.worker.call(|store, _| {
            store.delete_all()?;
            json(&store.capture_consent()?)
        })
    }

    pub fn diagnostics(&self) -> Result<String> {
        self.worker.call(|store, model| {
            let counts = store.db.query_row(
                "SELECT (SELECT count(*) FROM conversations),
                        (SELECT count(*) FROM messages),
                        (SELECT count(*) FROM chunks),
                        (SELECT count(*) FROM chunk_vectors),
                        (SELECT count(*) FROM index_jobs WHERE state IN ('pending', 'running')),
                        (SELECT count(*) FROM index_jobs WHERE state = 'waiting_model'),
                        (SELECT count(*) FROM index_jobs WHERE state = 'failed')",
                [],
                |row| {
                    Ok(Diagnostics {
                        conversations: row.get(0)?,
                        messages: row.get(1)?,
                        chunks: row.get(2)?,
                        vectors: row.get(3)?,
                        keyword_jobs: row.get(4)?,
                        embedding_jobs: row.get(5)?,
                        failed_jobs: row.get(6)?,
                        model_loaded: model.is_some(),
                    })
                },
            )?;
            json(&counts)
        })
    }

    pub fn configure_local_embedding(&self, assets: String, runtime: String) -> Result<()> {
        self.worker.call(move |_, model| {
            *model = Some(EmbeddingModel::open(
                &PathBuf::from(assets),
                &PathBuf::from(runtime),
            )?);
            Ok(())
        })
    }
}

#[derive(uniffi::Object)]
pub struct BrowserServer {
    _bridge: crate::browser_bridge::BrowserBridge,
}

impl MnemoCore {
    pub(crate) fn browser_policy(&self, provider: String) -> Result<u64> {
        let provider = parse_provider(&provider)?;
        self.worker.call(move |store, _| {
            let consent = store.capture_consent()?;
            if consent.paused
                || !consent
                    .sources
                    .get(provider.key())
                    .is_some_and(|source| source == "browser")
            {
                return Err(CoreError::ConsentRequired);
            }
            Ok(consent.generation)
        })
    }

    pub(crate) fn capture_browser(&self, payload: String, generation: u64) -> Result<String> {
        let event = crate::capture::decode_capture(payload.as_bytes())?;
        if event.source_kind != Source::Browser {
            return Err(CoreError::InvalidInput);
        }
        self.worker
            .call(move |store, _| store.capture_snapshot(payload.as_bytes(), generation))
    }
}

#[derive(Serialize)]
struct SearchResponse {
    mode: &'static str,
    results: Vec<crate::search::SearchResult>,
}

#[derive(Serialize)]
struct Diagnostics {
    conversations: u64,
    messages: u64,
    chunks: u64,
    vectors: u64,
    keyword_jobs: u64,
    embedding_jobs: u64,
    failed_jobs: u64,
    model_loaded: bool,
}

pub(crate) fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| CoreError::Storage)
}

fn parse_provider(value: &str) -> Result<Provider> {
    match value {
        "chatgpt" => Ok(Provider::Chatgpt),
        "claude" => Ok(Provider::Claude),
        "gemini" => Ok(Provider::Gemini),
        "unknown" => Ok(Provider::Unknown),
        _ => Err(CoreError::InvalidInput),
    }
}
