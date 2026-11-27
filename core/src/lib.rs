mod api;
pub mod ask_board;
pub mod board_search;
pub mod boards;
pub mod browser_bridge;
pub mod capture;
pub mod centroids;
mod chatgpt_export;
pub mod chunking;
pub mod claude_policy;
pub mod cli_discovery;
pub mod codex_protocol;
pub mod consent;
pub mod conversations;
pub mod embeddings;
pub mod evidence;
pub mod extraction;
pub mod import;
pub mod index_queue;
pub mod indexing;
mod integration_api;
pub mod intelligence;
pub mod intelligence_queue;
pub mod knowledge;
mod maintenance;
pub mod ollama;
pub mod overview;
pub mod payload;
pub mod rediscover;
pub mod search;
pub mod secrets;
pub mod store;
pub mod structured;
pub mod subprocess;
pub mod suggestions;
pub mod timeline;
pub mod transcript_watch;
pub mod transcripts;
pub mod types;
pub mod vectors;
mod workspace_api;

uniffi::setup_scaffolding!();

#[cfg(test)]
mod benchmarks;

#[cfg(test)]
mod workspace_flow;
