use crate::{
    api::{json, MnemoCore},
    claude_policy::ClaudeCode,
    codex_protocol::Codex,
    intelligence::{Disabled, IntelligenceProvider},
    intelligence_queue::ProviderSettings,
    ollama::Ollama,
    transcript_watch::{read_with_fingerprint, TranscriptWatch},
    transcripts::CliKind,
    types::{CoreError, Result},
};
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Serialize)]
struct TranscriptSelection {
    fingerprint: String,
    summary: crate::transcripts::TranscriptPreview,
}

#[uniffi::export]
impl MnemoCore {
    pub fn cli_preview(
        &self,
        path: String,
        kind: String,
        project_metadata: bool,
    ) -> Result<String> {
        let (transcript, fingerprint) =
            read_with_fingerprint(Path::new(&path), cli_kind(&kind)?, project_metadata)?;
        json(&TranscriptSelection {
            fingerprint,
            summary: transcript.preview()?,
        })
    }

    pub fn cli_import(
        &self,
        path: String,
        kind: String,
        project_metadata: bool,
        fingerprint: String,
    ) -> Result<String> {
        let (transcript, current) =
            read_with_fingerprint(Path::new(&path), cli_kind(&kind)?, project_metadata)?;
        if current != fingerprint {
            return Err(CoreError::InvalidInput);
        }
        self.worker.call(move |store, _| transcript.commit(store))
    }

    pub fn start_cli_watcher(
        self: Arc<Self>,
        path: String,
        kind: String,
        project_metadata: bool,
    ) -> Result<Arc<CliWatcher>> {
        let consent = self.worker.call(|store, _| store.capture_consent())?;
        if consent.paused {
            return Err(CoreError::ConsentRequired);
        }
        let mut watch = TranscriptWatch::new(
            Path::new(&path),
            cli_kind(&kind)?,
            project_metadata,
            consent.generation,
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::clone(&stop);
        let counted = Arc::new(AtomicU64::new(0));
        let imports = Arc::clone(&counted);
        let active = Arc::new(AtomicBool::new(true));
        let running = Arc::clone(&active);
        let thread = thread::Builder::new()
            .name("mnemo-cli-watch".into())
            .spawn(move || {
                while !cancelled.load(Ordering::Acquire) {
                    let stop = Arc::clone(&cancelled);
                    let result = self.worker.call(move |store, _| {
                        let result = watch.scan_cancellable(store, &stop);
                        Ok((watch, result))
                    });
                    match result {
                        Ok((returned, Ok(count))) => {
                            watch = returned;
                            imports.fetch_add(count as u64, Ordering::Relaxed);
                        }
                        _ => break,
                    }
                    thread::park_timeout(Duration::from_secs(2));
                }
                running.store(false, Ordering::Release);
            })
            .map_err(|_| CoreError::Storage)?;
        Ok(Arc::new(CliWatcher {
            stop,
            imports: counted,
            running: active,
            thread: Some(thread),
        }))
    }

    pub fn intelligence_settings(&self) -> Result<String> {
        self.worker
            .call(|store, _| json(&store.provider_settings()?))
    }

    pub fn update_intelligence_settings(&self, payload: String) -> Result<()> {
        if payload.len() > 2048 {
            return Err(CoreError::InvalidInput);
        }
        let settings: ProviderSettings =
            serde_json::from_str(&payload).map_err(|_| CoreError::InvalidInput)?;
        self.signal_intelligence_cancel(None)?;
        self.worker
            .call(move |store, _| store.save_provider_settings(&settings))
    }

    pub fn provider_inventory(&self, kind: String, binary: Option<String>) -> Result<String> {
        let binary = binary.map(PathBuf::from);
        match kind.as_str() {
            "codex" => json(&Codex { binary }.discover()),
            "claude_code" => json(&ClaudeCode { binary }.discover()),
            "ollama" => {
                let config = self.worker.call(|store, _| store.provider_settings())?;
                json(
                    &Ollama {
                        model: config.model,
                        local_only_confirmed: config.local_only,
                    }
                    .discover(),
                )
            }
            "disabled" => json(&Disabled.discover()),
            _ => Err(CoreError::InvalidInput),
        }
    }

    pub fn intelligence_jobs(&self) -> Result<String> {
        self.worker
            .call(|store, _| json(&store.intelligence_queue()?))
    }

    pub fn cancel_intelligence_job(&self, id: String) -> Result<()> {
        self.signal_intelligence_cancel(Some(&id))?;
        self.worker
            .call(move |store, _| store.cancel_intelligence(&id))
    }

    pub fn exclude_intelligence_source(&self, conversation: String, excluded: bool) -> Result<()> {
        self.signal_intelligence_cancel(None)?;
        self.worker
            .call(move |store, _| store.set_intelligence_exclusion(&conversation, excluded))
    }
}

impl MnemoCore {
    pub(crate) fn signal_intelligence_cancel(&self, id: Option<&str>) -> Result<()> {
        let active = self
            .active_intelligence
            .lock()
            .map_err(|_| CoreError::Storage)?;
        if let Some((active_id, flag)) = active.as_ref() {
            if id.is_none_or(|id| id == active_id) {
                flag.store(true, Ordering::Release);
            }
        }
        Ok(())
    }
}

#[derive(uniffi::Object)]
pub struct CliWatcher {
    stop: Arc<AtomicBool>,
    imports: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[uniffi::export]
impl CliWatcher {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = &self.thread {
            thread.thread().unpark();
        }
    }
    pub fn imported_files(&self) -> u64 {
        self.imports.load(Ordering::Relaxed)
    }
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
}

impl Drop for CliWatcher {
    fn drop(&mut self) {
        self.stop();
        // The worker owns its inputs and observes the stop flag before committing.
        self.thread.take();
    }
}

fn cli_kind(value: &str) -> Result<CliKind> {
    match value {
        "codex_cli" => Ok(CliKind::Codex),
        "claude_code_cli" => Ok(CliKind::ClaudeCode),
        _ => Err(CoreError::InvalidInput),
    }
}
