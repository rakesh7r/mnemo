use crate::embeddings::EmbeddingModel;
use crate::indexing::IndexWorker;
use crate::search::SearchFilter;
use crate::types::{CoreError, Provider, Result, Source};
use serde::Serialize;
use std::{path::PathBuf, sync::Arc};

#[derive(uniffi::Object)]
pub struct MnemoCore {
    worker: IndexWorker,
}

#[uniffi::export]
impl MnemoCore {
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            worker: IndexWorker::start(PathBuf::from(path))?,
        }))
    }

    pub fn insert_snapshot(&self, json: String) -> Result<String> {
        self.worker
            .call(move |store, _| store.ingest_snapshot(json.as_bytes()))
    }

    pub fn capture_snapshot(&self, payload: String, generation: u64) -> Result<String> {
        self.worker
            .call(move |store, _| store.capture_snapshot(payload.as_bytes(), generation))
    }

    pub fn capture_consent(&self) -> Result<String> {
        self.worker.call(|store, _| json(&store.capture_consent()?))
    }

    pub fn set_capture_paused(&self, paused: bool) -> Result<String> {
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

    pub fn search(
        &self,
        text: String,
        provider: Option<String>,
        from: Option<i64>,
        before: Option<i64>,
        offset: u32,
    ) -> Result<String> {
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
        self.worker
            .call(move |store, _| store.delete_conversation(&id))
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

#[derive(Serialize)]
struct SearchResponse {
    mode: &'static str,
    results: Vec<crate::search::SearchResult>,
}

fn json(value: &impl Serialize) -> Result<String> {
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
