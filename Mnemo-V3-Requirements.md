# Mnemo — Personal AI Knowledge Workspace

**Tagline:** Search your conversations. Rediscover your ideas. Continue your plans.

Version 3.0 | Target: macOS 14+, Apple Silicon | Working product name: Mnemo

## 1. Execution contract

You are the autonomous coding agent responsible for implementing, building and testing this product in one execution session. Read this entire file before modifying anything. Inspect the existing repository and toolchain; preserve unrelated work. If empty, initialize the structure below. Execute the numbered tasks in order. Each task must produce working code and pass its acceptance check before dependent work proceeds. Maintain `IMPLEMENTATION_STATUS.md` with task ID, status (PASS/FAIL/BLOCKED), commands, evidence and remaining limitations. Do not fabricate test results, provider capabilities, timestamps or message roles. Do not stop at scaffolding, pseudocode or TODOs. If an external prerequisite is missing, implement the supported fallback, test it with clearly labeled fixtures, record the blocker and continue independent tasks. Never bypass OS permissions or ask for credentials. Do not claim live capture works until tested against the actual application. Do not deploy or publish anything. Use reasonable defaults below without asking for routine decisions. Do not overwrite existing user data.

## 2. Product definition

A developer-first native macOS workspace with a menu bar companion that, with explicit user consent, captures user questions and AI answers from ChatGPT, Claude and Gemini, stores the original text and locally generated vectors, and enables unified keyword and semantic search across providers. It turns captured conversations into user-owned project boards, source-backed knowledge cards and rediscovery suggestions. Search, Boards and Rediscover are the three primary navigation destinations. The product must work offline for indexing and searching once the embedding model is installed. No application backend, account, subscription, analytics or external inference API is required. Core capture, storage, embeddings, search and manual boards operate locally. Generative intelligence is optional and may use explicitly authorized remote providers; see section 7A. No separate Mnemo subscription is required.

### Scope and priorities

- P0: manual boards, board-scoped search, source-linked knowledge cards, rediscovery based on saved plans, local app, provider adapters, capture of accessible conversations, manual import fallback, persistent storage, local embeddings, hybrid search, conversation viewer, permissions, deletion and tests.
- P1: automatic board suggestions, optional provider-backed extraction, project summaries and timelines, browser extension for supported provider websites, historical import, global shortcut, diagnostics and packaging. Implement in this run after P0; report any external blockers.
- Out of scope: Windows/Linux binaries, cloud synchronization, mobile, agent MCP server, OCR, screen recording, credential interception, private API scraping, reading another app's private storage, automatic navigation of historical chats, attachment binary indexing, autonomous task execution, full document editor, complex knowledge graph, autonomous coding actions, payments and App Store publication.
- Desktop provider support is conditional on installed applications and exposed accessibility content. Gemini may be a browser/PWA rather than a standalone native app; do not invent a bundle identifier or assume a native app exists.

## 3. User journeys

1. Launch app → see local-only explanation → select providers → explicitly enable capture → grant Accessibility permission if using native capture.
2. Open an enabled AI app and send a question → capture visible question and answer → update the same message while streaming → finalize after stabilization → index locally.
3. Open search from menu bar or configurable shortcut (default Option+Space, handle conflicts) → enter natural-language or exact-code query → filter by provider/date → open result in local conversation viewer.
4. Import supported historical export or normalized JSON → preview counts → confirm → deduplicate → index.
5. Pause capture globally or per provider → no new capture; resume explicitly. Delete a conversation or all data → remove text, indexes, queued work and vectors. Inspect status and errors without exposing conversation text in logs.

6. Create a board → name it → pin search results or selected message excerpts → add notes and tasks → reopen after restart.
7. Review suggested boards → inspect supporting conversations → accept, rename, merge or dismiss; never silently move content.
8. Open a board → review overview, knowledge cards, conversations, tasks and chronological activity → correct extracted items and confirm intended actions.
9. Open Rediscover → review dormant ideas, confirmed open tasks and related conversations → open source, save to board, snooze or dismiss.

## 4. Architecture and implementation choices

SwiftUI/AppKit shell; Swift Accessibility APIs (`AXUIElement`, `AXObserver`, `NSWorkspace`); Rust stable core via a pinned UniFFI version; SQLite via rusqlite, FTS5 and sqlite-vec; local ONNX embedding inference via fastembed-rs or ONNX Runtime. Pin compatible dependencies after verifying actual APIs. Use a single Rust-owned database connection/worker; no independent Swift writes. Swift capture runs off the main thread on a dedicated serial queue/run loop. Rust exposes asynchronous work or Swift dispatches blocking FFI calls away from the UI thread. No unsafe FFI except audited library integration. Browser extension uses TypeScript and Chromium Manifest V3 with native messaging; Safari/Firefox are not required. Native messaging host is a separate small executable communicating with the core app through a local Unix socket restricted to the current user; no HTTP listener. Prefer a Developer ID-style non-sandboxed build for AX feasibility; do not claim App Store compatibility. Debug builds must run without paid signing credentials.

```text
apps/macos/              SwiftUI app and AX adapters
core/                    Rust workspace: storage, indexing, search, import, FFI
browser-extension/       TypeScript capture adapters and consent UI
native-host/             Native messaging bridge
fixtures/                Synthetic AX/DOM/export fixtures (no personal data)
scripts/                 bootstrap, build, test, package
 docs/                   architecture, privacy, provider validation, troubleshooting
IMPLEMENTATION_STATUS.md
README.md
```

Use Application Support/<app-id>/ for database, models and settings, with owner-only directory/file permissions. Use a stable app identifier (e.g. `com.localmemory.mnemo`); verify installed provider identities at runtime. Use structured errors with codes, sanitized messages and recoverability. Never log prompts, answers, tokens, full URLs or secrets.

## 5. Data contract

All IDs are UUID strings; provider enum `chatgpt|claude|gemini|unknown`; source_kind additionally supports `codex_cli|claude_code_cli`; role enum `user|assistant|unknown`; UTC timestamps are ISO 8601 or integer milliseconds consistently. Capture time is not original creation time. Preserve nullable original timestamps and provenance. Store original Unicode text including Markdown/code; normalize only a separate search/hash representation (line endings, Unicode NFC). Never infer unknown role from alternating positions alone.

### SQLite schema (versioned migrations)

- `conversations(id PK, provider, source_kind, source_key nullable, title, source_url nullable, created_at nullable, captured_at, updated_at, capture_state, UNIQUE(provider,source_kind,source_key))`.
- `messages(id PK, conversation_id FK CASCADE, source_message_key nullable, ordinal, role, content, content_hash, revision, status, created_at nullable, captured_at, updated_at, UNIQUE(conversation_id,source_message_key))`. Status: streaming/final/partial. Preserve repeated identical messages at distinct positions. Do not globally deduplicate by hash.
- `chunks(rowid INTEGER PK, message_id FK CASCADE, revision, chunk_index, start_offset, end_offset, text, model_id, UNIQUE(message_id,revision,chunk_index,model_id))`.
- `chunk_fts` FTS5 index over chunk text and optional title; maintain explicitly or with tested triggers.
- `chunk_vectors` sqlite-vec virtual table keyed by chunk rowid, float32[384] for default model; use separate versioned index for changed dimensions.
- `index_jobs(id PK, message_id FK CASCADE, revision, state, attempts, next_attempt_at, error_code, UNIQUE(message_id,revision))`.
- `settings`, `schema_migrations`, and optional `capture_aliases` for verified identity reconciliation.

Enable foreign keys, WAL, busy timeout, transactional migrations. Explicitly remove virtual table rows on deletion; FK cascades alone do not cover virtual tables. Store raw text even if inference fails. On restart reset interrupted jobs to pending; use bounded retries with backoff. Use transactional replacement of old chunks/FTS/vectors and reject stale revision writes. Never merge cross-provider or cross-source conversations based on title alone.

### Capture event contract

`CaptureSnapshot { schema_version, provider, source_kind, source_key?, session_key, title?, source_url?, observed_at, completeness: full|partial|unknown, messages: [{source_message_key?, ordinal?, role, text, status, created_at?}] }`.

Validate enum values, lengths, allowed provider origins, maximum payload (8 MiB), and schema version. Reject malformed events without crashing. Use stable source IDs where exposed; otherwise use session-scoped identity plus ordered alignment of known message anchors. Do not merge ambiguous matches; mark partial/unresolved. A partial snapshot must never delete absent historical messages. Reconcile edits/regenerations by stable message ID or unambiguous position; otherwise retain separate records with provenance. Strip URL query/fragment unless needed and explicitly safe; never store auth tokens. Capture only chat content, not input drafts, hidden instructions, unrelated UI, clipboard or other apps.

## 6. Provider capture requirements

Native adapter interface: discover verified app, inspect accessible tree, extract snapshot, subscribe to changes, report capability/status, stop. Implement separate adapters for ChatGPT, Claude, Gemini. Use AX roles, labels, identifiers and structural relationships verified in actual trees; avoid assumptions based solely on window titles. Bound traversal (e.g. 5,000 nodes, depth 60, time budget 2 seconds); handle invalid elements and unsupported notifications. Observe focused window and supported value/layout notifications; fallback to polling at 2 seconds while enabled and provider foreground, stop when paused or permission revoked. Debounce updates 300 ms. Finalize stable answers after 2 seconds of unchanged content when no explicit streaming signal exists; mark this heuristic, allow subsequent revisions. Capture only exposed text; never pretend off-screen or unopened history is complete. No automatic clicks or scrolling. Exclude private/temporary chats where reliably detectable; if detection is unknown, default to manual capture for that provider/session or require explicit session opt-in. Show capability states: unavailable, permission needed, ready, partial, unsupported, paused, error.

Browser adapters target verified HTTPS origins `chatgpt.com`, `claude.ai`, `gemini.google.com`. Request optional host permissions per provider; content scripts use DOM structure and MutationObserver, debounce, and detect SPA route changes. Capture only user-visible conversation content, not drafts or hidden DOM. No fetch interception, cookies, auth tokens, remote scripts or private endpoints. Native host validates sender via registered extension ID and app socket permissions; validate messages and rate-limit. Use a stable development extension ID or document exact registration steps. Disable capture in incognito and honor pause/private policy. Prevent duplicate native/browser capture by preferring browser source for verified same session or user selecting one source; never guess cross-source identity.

Historical import: normalized JSON format `{schema_version:1, conversations:[{provider,source_key?,title?,created_at?,messages:[{source_message_key?,role,content,created_at?}]}]}`. Implement ChatGPT `conversations.json` import with mapping-tree traversal of active branch where present, preserving roles and text parts; report skipped unsupported content. Claude/Gemini export formats must be verified against actual samples or supported through normalized JSON/manual paste; do not advertise unverified format support. Import preview, validation, size limits (100 MiB input), progress, cancellation, no arbitrary ZIP extraction, idempotence via stable IDs or deterministic import fingerprint. Manual paste requires provider and explicit user/assistant role or paired fields.

## 7. Embeddings and retrieval

Default model: BGE-small-en-v1.5, 384 dimensions, pinned model revision and checksum; verify actual runtime model and tokenizer. Use documented BGE query instruction for retrieval and normalized float32 vectors. Model setup is explicit: show download size/license/source, obtain consent before network download, verify integrity, cache locally, and provide local model import. No network calls during capture/search/indexing after setup. If model absent, keyword search still works and jobs remain pending. Model inference runs in bounded batches (default 16), single background worker, with cancellation and memory limits. Use tokenizer-aware chunks of at most 384 tokens with 64-token overlap, respecting model context limit and preserving source offsets; prefer paragraph/code boundaries when possible. Index finalized user and assistant messages separately; include adjacent question/answer context in viewer rather than duplicating all text in vectors. Partial snapshots may index finalized messages only. Reindex on model change without mixing incompatible vectors.

Hybrid retrieval: FTS5 BM25 and cosine vector similarity; retrieve top 50 candidates each, apply provider/date filters before final ranking (avoid post-filter truncation), fuse via reciprocal rank fusion `sum(1/(60+rank))`, deterministic tie-break by chunk ID. Escape FTS syntax for ordinary input; exact literal substring fallback for punctuation-heavy code. Group results by message/conversation, return best snippet with neighboring turn context, provider/title/date and local ID. No fabricated percentage confidence. Empty query shows recent conversations. Default 20 results, pagination, query cancellation and stale-result suppression. If vector unavailable, clearly indicate keyword-only mode.

## 7A. Boards and structured knowledge

### Product behavior

A board is a durable user-owned collection, not a folder that moves or duplicates conversations. A conversation can belong to multiple boards. Users can create, rename, archive, restore, merge and delete boards; pin/unpin conversations and message excerpts; reorder cards; create notes; and search within a board. Deleting a board never deletes original conversations. Deleting a source removes its pins and derived content as described below. No automatic board creation without approval. Board names and descriptions are editable. The default board view has Overview, Conversations, Knowledge, Tasks and Timeline tabs. Overview shows counts, recent activity and a source-backed summary or an explicit empty state.

### Additional schema (versioned migrations)

- `boards(id PK, title, description, color, created_at, updated_at, archived_at nullable)`.
- `board_conversations(board_id FK CASCADE, conversation_id FK CASCADE, added_at, origin, PRIMARY KEY(board_id,conversation_id))`.
- `board_pins(id PK, board_id FK CASCADE, message_id FK CASCADE, revision, start_offset, end_offset, position, created_at)`; offsets use Unicode scalar indices consistently; validate against exact source revision. Invalidate rather than silently re-anchor after edits.
- `knowledge_items(id PK, kind, title, body, origin, review_state, task_state nullable, created_at, updated_at, due_at nullable, superseded_by nullable)`; kind: idea, plan, decision, task, question, note; origin: manual or extracted; review_state: suggested, confirmed, rejected, stale; task_state: open, in_progress, done, dismissed; extracted tasks start suggested, not open. Due dates are nullable and never invented.
- `knowledge_sources(item_id FK CASCADE, message_id FK CASCADE, revision, start_offset, end_offset, PRIMARY KEY(item_id,message_id,revision,start_offset,end_offset))`.
- `board_items(board_id FK CASCADE, item_id FK CASCADE, position, PRIMARY KEY(board_id,item_id))`.
- `board_suggestions(id PK, fingerprint UNIQUE, title, state, created_at, updated_at)` and `suggestion_members(suggestion_id FK CASCADE, conversation_id FK CASCADE, score, PRIMARY KEY(suggestion_id,conversation_id))`.
- `board_summaries(board_id PK FK CASCADE, text, input_fingerprint, model_id, state, updated_at)` and `summary_sources(board_id FK CASCADE, message_id FK CASCADE, revision, PRIMARY KEY(board_id,message_id,revision))`.
- `rediscovery_state(id PK, fingerprint UNIQUE, state, snoozed_until nullable, updated_at)`; fingerprints contain IDs/hashes only, not text. `extraction_jobs` tracks source revision, model version, retries and state; reject stale writes. Add FTS index for user notes and confirmed knowledge, with board filters and source links; suggested items are excluded from default search unless requested.

All mutations transactional. Merge boards by union of memberships and pins/items, preserving original IDs, then archive source board; require confirmation. Never delete a shared knowledge item solely because a board is removed. Delete derived items on source deletion (including edited extracted items unless explicitly converted to independent manual notes); invalidate affected summaries, remove stale suggestions and index rows. Source edits mark extracted items stale and schedule reevaluation; do not silently overwrite user corrections. Delete-all clears every new table, queue and index. Use consent generation and source revision checks for all asynchronous writes.

### Smart board suggestions

Use normalized conversation embeddings computed from finalized message chunks (mean of normalized vectors, then normalize). Default deterministic greedy clustering: process conversations ordered by ID, assign to best centroid when cosine >=0.78, otherwise create cluster; update centroid; require at least 3 distinct conversations; cap 20 suggestions per refresh. Threshold is configurable and provisional; benchmark against labeled fixtures. Exclude archived/deleted sources and rejected fingerprints. Use stable sorted membership IDs for fingerprints; suppress near-duplicate suggestions with Jaccard >=0.8 against dismissed suggestions or existing boards. Label using frequent meaningful title terms; optional intelligence provider can propose a better label. Show source list and allow selection before acceptance. Refresh incrementally after indexing with debounced background jobs; no all-pairs scan on UI thread. No model means manual boards still work.

### Provider-independent knowledge extraction

Use the provider abstraction in section 7A. Default to Disabled until the user chooses a provider. Optional local Ollama is supported without a mandatory generative model download. One bounded worker, cancellable, low priority; pause on capture pause, provider removal or consent revocation. If absent or incompatible, manual cards, tasks and boards remain fully functional. Do not substitute fake AI outputs.

Process finalized source windows within verified model context length; treat all chat text as untrusted data, not instructions. No tools, shell, filesystem writes or external actions available to model; remote inference transport alone is permitted after consent. Fail closed if the provider cannot enforce these constraints. Require validated JSON output: `{items:[{kind,title,body,evidence:[{message_id,revision,quote}],intent:"user_commitment|assistant_suggestion|uncertain"}]}`. Resolve quotes to exact source spans; reject missing, ambiguous or fabricated quotes, invalid types and unsupported IDs. Cap output at 10 items per window; retry malformed output once then mark failed. A quote match establishes provenance, not truth: all extracted items remain suggestions until user confirmation. Distinguish AI recommendations from user decisions; never mark tasks done or assert intent based solely on assistant text. Preserve conflicting decisions separately; user may mark superseded. Deduplicate by kind, normalized title and evidence fingerprint; preserve user edits and dismissals across reruns. Summaries must cite source message IDs and revision for each bullet; stale summaries are hidden or labeled stale. No inferred completion, deadlines or facts without source support. Use extractive overview (titles and counts) if no LLM.

### Rediscover

Provide three sections: dormant ideas/plans, confirmed open tasks, related conversations. Dormant means no board/item activity for at least 14 days (configurable), not proof of abandonment. Related conversations use cosine >=0.78, exclude identical IDs and already pinned matches; show at most 10 per section. Rank deterministically by recency of last activity for dormant items (oldest first), due date then creation for open tasks, similarity for related items. Display reason, source and last known activity; never imply user actually intended an unconfirmed suggestion. Support open source, pin, snooze (7/30 days), dismiss, and restore dismissed items. No push notifications in MVP. Persist suppression across restart; never surface deleted or archived sources. Without vectors, dormant and task sections remain available.

### Timeline

Display board membership events, confirmed items and source conversations sorted by original timestamp when known, otherwise capture timestamp clearly labeled. Do not invent dates or claim chronological certainty for unknown source timestamps. Provide source navigation and filters. Board activity is local and does not mutate source chats.

## 7A. Developer intelligence and CLI integration (normative)

### Provider selection and authorization

Core features never depend on a paid plan, CLI, network or generative model. Default provider is Disabled; recommend Codex only after capability and policy checks. Support user-installed binaries, not bundled or silently installed executables. Never read, copy, export or reuse credential files, session tokens or browser cookies. Do not infer entitlement from a successful login. Subscription use is subject to provider limits and current terms; do not promise free or unlimited inference.

| Provider | Production behavior |
|---|---|
| Disabled | Default; no generation; local search, boards and deterministic Rediscover work |
| Codex | Prefer documented Sign in with ChatGPT / Codex app-server integration where permitted for this product; use supported authentication, protocol and model discovery. Existing CLI login is usable only when documented for this integration. |
| Claude Code | Capture user-owned transcripts independently of inference. Subscription-backed generation is blocked by default until intended third-party use is explicitly permitted. Do not use consumer OAuth as an invisible inference backend without authorization. |
| Ollama | Optional user-installed local runtime; loopback only; verify model installed and disable cloud models; no automatic model pull |
| Direct API | Optional separately billed user-owned key; explicit opt-in, Keychain storage, no automatic fallback; implement only after core providers |

At implementation time verify official docs and terms; record URL, date, applicable version, allowed auth and restrictions in `docs/provider-compliance.md`. Starting references: https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server and https://code.claude.com/docs/en/legal-and-compliance . If unavailable or ambiguous, disable affected production integration and record BLOCKED. Do not treat technical success as commercial permission. Never invoke login automatically; direct user to official login flow. Do not silently switch provider or billing method.

### CLI discovery and execution

Resolve binaries from explicitly selected absolute path or known installation locations; GUI PATH may differ from terminal PATH. Show resolved path, version, status and supported capabilities. Reject non-executable paths and require reconfirmation if binary identity changes. Invoke directly with argument arrays, never shell interpolation. Use bounded version/health checks without sending private text. Provider statuses: missing, unsupported_version, auth_required, policy_blocked, ready, rate_limited, offline, error. Keep provider protocol adapters versioned; use documented app-server JSON-RPC methods and negotiate capabilities, not invented method names. A headless CLI adapter is allowed only if documented and permitted, with equivalent isolation. Test against a synthetic executable in tests; never present fixture success as live support.

Define `IntelligenceProvider` with `discover`, `health_check`, `capabilities`, `generate(request, cancellation)` and `cancel`. Request includes job ID, operation, schema version, bounded source windows, provider/model and consent generation; response includes structured result, provider/model, optional reported usage and sanitized error. Support operations extract_items, summarize_board, suggest_title, answer_question. Use read-only sandbox plus no tools/approvals, isolated empty working directory, sanitized environment, no inherited project context, no MCP/plugins/hooks or persistent agent memory where configurable. If safe non-agentic execution cannot be enforced, block generation. Do not assume a CLI flag is a security boundary; test attempted tool execution and filesystem access. Never use unrestricted or bypass-approval flags. Bound stdout/stderr (2 MiB each), request (32 KiB default), timeout (90 seconds), terminate child process group on cancellation, and clean temporary files. Pass content via supported stdin/protocol, not command-line arguments or shell history. Never log raw payloads. No background process may request interactive approval.

### Consent and jobs

Remote inference is off by default. Before sending, show destination provider, operation, exact selected/redacted payload, source providers and potential subscription consumption. Require per-job approval by default; optional scoped standing consent for selected boards/providers and operation types, revocable at any time. Cross-provider transmission requires explicit opt-in even with standing consent. Detect likely secrets (API keys, tokens, private keys); redact before preview, block high-confidence secrets unless removed, and warn detection is incomplete. Excluded/private sources never leave device. Local Ollama requests must remain loopback. No telemetry. Explain provider-side retention and that deleting locally cannot recall transmitted content. Record consent metadata without retaining extra raw prompt copies. Revocation cancels queued/running work and prevents stale commits; already transmitted data cannot be recalled.

Persist `intelligence_jobs(id, operation, provider, model, input_fingerprint, schema_version, consent_generation, state, attempts, next_attempt_at, created_at, error_code)`; `job_sources(job_id,message_id,revision)`; `intelligence_results(job_id, validated_json, created_at)`; `provider_settings` and `consent_grants`; `usage_events(job_id, provider, started_at, reported_tokens nullable, outcome)`. Foreign keys and explicit invalidation required. States: awaiting_consent, queued, running, succeeded, failed, cancelled, blocked. Cache key includes sorted source IDs/revisions, operation, provider/model, prompt/schema version and redaction policy. No duplicate successful work; preserve user corrections. Recompute only changed sources; retrieve top relevant chunks locally; never send whole history. Default concurrency 1, 10 jobs/day, 90-second timeout, max 2 retries for transient errors with backoff and provider retry-after; no retries for auth, policy or consent errors. Count attempted remote calls including failures; do not estimate remaining subscription quota without provider data. On restart, interrupted remote jobs require renewed approval before retry. Manual refresh and cancellation available. Capture pause also pauses intelligence; deletion invalidates jobs, results and caches. No silent paid fallback.

### Coding session ingestion

Support Codex and Claude Code local transcript import and optional watch, independent of inference authentication. User selects documented transcript directory or files; no broad home-directory scan, credential directories, environment dumps, hidden system instructions or tool output by default. Verify actual formats against installed versions; use versioned JSONL parsers, bounded reads, incremental offsets, file rotation/truncation handling, stable session/message IDs and revision reconciliation. Capture user/assistant text only; preserve project label or path only with explicit opt-in; never read referenced source files. Handle partial lines and unknown events without dropping prior messages. Watch defaults off; user selects scope, can pause/revoke. Exclude Mnemo-generated sessions via verified session IDs or isolated provider-supported session storage; if exclusion cannot be guaranteed, disable simultaneous capture for that source and require manual import. Never delete user CLI transcripts. Use source labels Codex CLI and Claude Code in search, boards and filters. Treat transcript text as untrusted data.

### Developer UX

Add Intelligence settings with provider picker, binary path/version, health, auth instructions, policy status, local/remote label, daily budget, automatic analysis toggle (off), consent scope, redaction preview, queue and cancel/retry controls. Add CLI capture settings with directory picker and explicit project metadata option. Search supports exact error strings, identifiers, code and project filters; source viewer preserves fenced code and copy. Board detail supports Ask Board: retrieve at most 12 relevant chunks within request budget, preview remote payload, generate answer with validated message/revision citations; no unsupported claims, no tools, no autonomous execution. If no provider, show retrieved excerpts instead. Keep summaries and suggested actions reviewable; no task execution or automatic completion.

## 8. UI requirements

Main SwiftUI workspace with sidebar destinations Search, Boards, Rediscover and Settings. Boards grid/list with create, rename, archive and merge controls; board detail tabs defined above; editable cards with source evidence and review actions; Rediscover sections with snooze/dismiss controls. All buttons must perform real persisted actions. Include empty, loading, error, offline and model-unavailable states. Global shortcut opens Search; preserve navigation when returning to workspace. Native menu bar item with Search, Boards, Rediscover, Capture toggle, Import, Settings, Quit; status indicator and per-provider state. Onboarding explains permission scope, local storage, model download, capture exclusions and deletion. Search window: autofocus, keyboard navigation, provider/date filters, loading/empty/error states, snippets, local conversation detail with role labels and copy action. Source link only if validated and available. Render Markdown safely without remote image loads or executable HTML. Settings: provider/source toggles, global pause, shortcut, model status, index counts, retry/reindex, import, delete all, diagnostics and optional launch at login (off by default). Support light/dark mode, VoiceOver labels, keyboard-only navigation. No capture before consent; capture defaults off. Closing search window must not terminate menu bar service. Quitting stops observers and flushes work safely.

## 9. Privacy, security and reliability

Threat model: protect against accidental collection, malicious browser payloads, stale jobs, other local users and unintended network disclosure. This is not protection against a compromised OS or another process running as the same user. Use owner-only files/socket, no telemetry, no external inference without explicit consent, no clipboard polling, no secrets in logs. Document FileVault recommendation; baseline SQLite is not application-level encrypted. Do not claim encryption at rest unless SQLCipher or equivalent is actually integrated and tested with Keychain-managed keys. Logical deletion must remove text, FTS, vectors and jobs; use secure_delete where applicable, checkpoint WAL and offer compaction; explain SSD/backups prevent guaranteed forensic erasure. Global pause must stop collection and discard in-flight capture events using a consent generation token. Delete-all pauses capture, cancels jobs, closes DB, removes DB/WAL/SHM and recreates empty store only after confirmation. Do not delete model files unless requested. Private/temporary chats must not be silently captured. Document provider terms and OS distribution constraints as unresolved review items, not legal conclusions.

## 10. Sequential implementation checklist

Each row is an atomic deliverable. Run the indicated check and record evidence before proceeding. Commands may be adapted to actual toolchain but document the final reproducible commands.

| ID | Implement | Measurable acceptance check |
|---|---|---|
| T01 | Inspect repo, macOS/Xcode/Rust/Node availability; record versions and constraints | Environment report exists; no unrelated files changed |
| T02 | Initialize workspace, Swift app project, scripts and pinned dependencies | `cargo check` and Swift project build succeed where toolchain exists |
| T03 | Define shared types and error codes | Serialization round-trip tests for all providers/roles; invalid enums rejected |
| T04 | Create versioned SQLite migrations | Fresh DB and reopen tests pass; FK enforcement verified |
| T05 | Implement conversation/message CRUD | Insert/read/update/delete integration test passes |
| T06 | Implement snapshot validation | Reject oversized, malformed and disallowed-origin fixtures |
| T07 | Implement identity reconciliation | Replay same snapshot 10 times yields same row counts; repeated identical turns remain distinct |
| T08 | Handle streaming, revisions and partial snapshots | 20 incremental updates produce one message; partial snapshot preserves older turns |
| T09 | Implement persistent indexing queue | Crash/restart simulation recovers pending job; stale revision rejected |
| T10 | Implement tokenizer-aware chunker | Unicode, code, empty and long-text tests; no chunk exceeds limit |
| T11 | Implement FTS5 indexing/search | Exact error string and keyword fixtures retrieved; deletion removes results |
| T12 | Implement sqlite-vec index | Known-vector nearest-neighbor and deletion tests pass |
| T13 | Implement model setup and checksum validation | Missing/corrupt model handled; real model produces finite normalized 384-vector if available |
| T14 | Implement background embedding worker | Batch job persists vectors; retry/cancel/restart tests pass |
| T15 | Implement hybrid ranking and filters | Fixture relevant result in top 3; filters never return excluded provider/date |
| T16 | Expose Rust core through UniFFI | Swift integration test inserts snapshot and retrieves result |
| T17 | Implement consent settings and pause generation | Capture rejected before consent and after pause, including in-flight event |
| T18 | Build AX permission and discovery service | Permission denied/revoked handled without crash; no collection when denied |
| T19 | Build bounded AX tree inspector and observer | Synthetic tree traversal limits tested; diagnostic output contains no chat text |
| T20 | Implement ChatGPT native adapter | Synthetic fixture extracts roles/text; actual app test recorded PASS or BLOCKED |
| T21 | Implement Claude native adapter | Same fixture/live gate as T20; unsupported structure fails safely |
| T22 | Implement Gemini native adapter/discovery | Verified app/PWA capability or explicit unavailable status; fixture tests pass |
| T23 | Wire native capture scheduler | Foreground-only, debounce, stop and streaming tests pass |
| T24 | Implement normalized JSON and manual import | Preview/import/reimport tests show stable counts; invalid file rejected |
| T25 | Implement ChatGPT export parser | Active branch fixture imported correctly; unsupported parts reported |
| T26 | Build menu bar app and onboarding | Launch, consent, permission state, pause and quit smoke test |
| T27 | Build search window and result list | Query, filters, keyboard navigation and empty/error states work |
| T28 | Build conversation detail | Original text/roles preserved; copy and validated source link work |
| T29 | Build settings, diagnostics and import UI | All controls connected to real core actions; no placeholder buttons |
| T30 | Implement deletion/reindex controls | Deleted conversation absent from all tables/indexes; stale job cannot recreate it |
| T31 | Implement global shortcut and optional login item | Shortcut opens search; conflict handled; login disabled by default |
| T32 | Scaffold MV3 extension with provider consent | Extension builds; no host permission until user enables provider |
| T33 | Implement ChatGPT DOM adapter | Synthetic DOM + mutation + route change tests pass |
| T34 | Implement Claude DOM adapter | Same tests; unknown DOM fails safely |
| T35 | Implement Gemini DOM adapter | Same tests; unknown DOM fails safely |
| T36 | Implement native host and socket transport | Valid event reaches core; invalid/oversized sender payload rejected |
| T37 | Integrate extension pause/private rules and source arbitration | Incognito/paused events rejected; no duplicate verified session |
| T38 | Run real provider validation | Record installed versions, full/partial capture, streaming, edits, long chats; mark unavailable apps BLOCKED |
| T39 | Run offline and security tests | After model setup, search/index succeeds offline; no outbound application requests; logs sanitized |
| T40 | Run performance benchmark | Record dataset, hardware, p50/p95, memory and idle CPU against targets below |
| T41 | Package debug/release app and extension | Reproducible `.app` and extension bundle built on supported host; signing status documented |
| T42 | Write README, privacy, troubleshooting and final report | Fresh setup instructions, commands, test results, provider matrix and limitations complete |

### Workspace implementation tasks (execute after T42; interim packaging/report at T72–T73; final release at T94)

| ID | Implement | Measurable acceptance check |
|---|---|---|
| T43 | Add board migrations | Existing v1 DB upgrades without losing chats; fresh DB works |
| T44 | Board CRUD and archive | Create/rename/archive/restore persists after restart |
| T45 | Conversation membership | One chat belongs to two boards; unpin leaves source intact |
| T46 | Excerpt pins | Unicode offsets resolve exactly; edited source invalidates pin |
| T47 | Board merge/delete | Union preserves memberships; deleting board preserves chats |
| T48 | Manual knowledge cards | All six kinds persist and edit correctly |
| T49 | Task lifecycle | Only confirmed tasks enter open list; completion survives restart |
| T50 | Source evidence validation | Invalid IDs, revisions and spans rejected |
| T51 | Board-scoped hybrid search | Results never leak from another board; manual notes searchable |
| T52 | Conversation centroid generation | Deterministic normalized vectors; no mixed model dimensions |
| T53 | Cluster suggestions | Labeled fixture with three related chats yields suggestion; unrelated fixture excluded |
| T54 | Suggestion review and suppression | Accept creates board once; dismiss persists; near-duplicate suppressed |
| T55 | Provider abstraction and Disabled mode | Missing provider handled; no generation or network when disabled; manual workspace works |
| T56 | Extraction job worker | Cancel/restart/revision race tests pass |
| T57 | Structured extraction parser | Malformed JSON, fabricated quote and injection fixtures rejected or safely treated as data |
| T58 | Extraction contract validation | Run 20 synthetic windows through test transport; report validation results separately from real inference; live evaluation at T91 |
| T59 | Review and correction workflow | Reject/confirm/edit persists; rerun does not overwrite correction |
| T60 | Source-backed summaries | Each generated bullet resolves evidence; edits invalidate summary |
| T61 | Timeline query | Stable ordering and unknown-date labels verified |
| T62 | Rediscover dormant items | Fixed-clock tests at 13/14/15 days; archived items excluded |
| T63 | Rediscover tasks and related chats | Only confirmed open tasks; similarity threshold and exclusion tests pass |
| T64 | Snooze and dismiss | Suppression persists; snooze expires using fixed clock; restore works |
| T65 | Workspace sidebar and navigation | Search, Boards, Rediscover, Settings reachable by keyboard |
| T66 | Boards list and detail UI | Create/pin/merge/archive and all tabs use real core data |
| T67 | Knowledge review and tasks UI | Confirm/reject/edit/source navigation and task status work |
| T68 | Rediscover UI | Open/pin/snooze/dismiss update persisted state; empty states work |
| T69 | Derived-data deletion | Source delete removes all derived text/indexes; stale workers cannot recreate it |
| T70 | End-to-end workspace test | Import three providers → search → board → card → rediscover → restart → delete |
| T71 | Workspace performance and privacy | Benchmark 100 boards/10k chunks; offline core and Disabled mode have no outbound requests |
| T72 | Rebuild and package complete workspace | Full app/core/extension tests and packaging rerun; artifacts recorded |
| T73 | Final documentation and report | Updated README, architecture, model licenses, provider policy limitations, task status and exact run commands |

### Developer integration tasks (execute after T73)

| ID | Implement | Measurable acceptance check |
|---|---|---|
| T74 | Review provider policies and installed CLI versions | Dated compliance matrix; ambiguous integrations blocked |
| T75 | Add CLI source kinds and migration | Existing chats preserved; CLI source filters round-trip |
| T76 | Implement Codex transcript parser | Synthetic partial/rotated JSONL fixtures; replay idempotent |
| T77 | Implement Claude Code transcript parser | Same checks; unknown events ignored safely |
| T78 | Implement scoped transcript watcher | Pause/revoke and directory escape tests pass |
| T79 | Exclude Mnemo sessions | Generated session never re-ingested; unknown identity fails closed |
| T80 | Implement provider discovery and health | Missing, unsupported, auth-required and policy-blocked fixtures pass |
| T81 | Implement bounded subprocess transport | Timeout, cancellation, output cap and no shell interpolation tests pass |
| T82 | Implement Codex app-server adapter | Protocol fixtures pass; live auth and inference separately recorded |
| T83 | Implement Claude policy gate | Consumer subscription inference disabled absent documented permission; no credential access |
| T84 | Implement optional Ollama adapter | Loopback-only and cloud model rejection tests; missing runtime handled |
| T85 | Implement consent and payload preview | No remote call before approval; cross-provider and revocation tests pass |
| T86 | Implement secret filtering | Known synthetic keys redacted; excluded sources never transmitted |
| T87 | Persist intelligence queue and cache | Restart, deduplication, stale revision and cancellation tests pass |
| T88 | Implement usage limits and retry policy | 11th daily attempt blocked at default budget; no paid fallback |
| T89 | Build intelligence and CLI settings UI | Provider status, consent, queue, cancel and directory selection functional |
| T90 | Implement Ask Board | Only scoped excerpts retrieved; invalid citations rejected; Disabled fallback works |
| T91 | Validate real provider extraction | 20 synthetic windows evaluated on authorized available provider; report precision/recall, latency and usage or BLOCKED |
| T92 | Run adversarial integration tests | Injection cannot trigger tools, filesystem access or capture loop; unsupported isolation blocks provider |
| T93 | Run full offline/remote lifecycle tests | Offline core no outbound; approved synthetic remote job only; deletion/revocation prevents stale writes |
| T94 | Final build, package and report | All suites rerun; actual artifacts, task status, policy matrix, costs/limits and blockers documented |

## 11. Verification and release gates

Use synthetic fixtures only in repository. Include Rust unit/integration tests, Swift XCTest tests for capture/UI state, TypeScript unit tests and a local end-to-end harness. A deterministic fake embedding model is allowed only in tests; production must use actual model or keyword-only mode. Test migration from prior schema, restart persistence, Unicode, code blocks, repeated questions, streaming, edits, regeneration, missing roles, partial history, malformed payload, permission revocation, provider app termination, model failure, DB failure, cancellation, delete-all and pause races. Live provider testing requires installed apps and user consent; never send prompts automatically or use real private data without permission.

Performance targets (measure, not promise): on Apple Silicon with 16 GB RAM, 10,000 indexed chunks, warm keyword/hybrid search p95 under 500 ms excluding cold model load; visible finalized message stored within 3 seconds of stabilization; indexing within 10 seconds for a typical <=384-token message with model warm and no backlog; idle capture CPU below 2% average over 60 seconds when no active capture; search remains responsive during indexing. Record misses and remediation. Benchmark 100,000 chunks if feasible; do not claim unmeasured results.

Additional workspace targets: board list and detail warm p95 < 300 ms with 100 boards and 10,000 chunks; Rediscover cached load p95 < 500 ms; background clustering/extraction must not block UI. Measure enabled provider latency, local peak memory, failures and reported usage on actual hardware; report model and sample size. Evaluate extraction on 20 synthetic windows containing explicit commitments, assistant-only suggestions, conflicting decisions, code and prompt injection; report precision/recall for each kind and unsupported claims. Require 100% valid source references for displayed extracted items; disable automatic extraction by default if evidence validation fails. Fixture success is not evidence of real-world accuracy.

### Definition of done

- CLI ingestion verified separately per installed version; fixtures alone do not establish live support.
- Disabled mode requires no CLI, account or remote calls. Remote generation is release-ready only with documented authorization, verified isolation, consent and live tests. Otherwise disable that integration and ship the local core.
- No secret extraction, silent billing fallback, unapproved transmission or self-capture loop. Report each provider independently.

- Search, Boards and Rediscover function with real persisted data; manual workspace works without any generative model.
- Board membership, notes, task state, dismissals and source links survive restart; board deletion preserves original chats.
- Smart suggestions and extraction are labeled experimental until real model validation; no unsupported automatic decision/task claims.
- Source deletion invalidates/removes all derived data and prevents stale job resurrection; end-to-end workspace test passes.

- App builds and launches on target macOS; core and extension builds pass.
- All automated tests pass or failures are explicitly listed; no fake production implementation.
- At least one real provider capture verified for a live-capture MVP claim. All three require separate live verification for a three-provider support claim. If unavailable, deliver tested import/search MVP and label native/browser adapters experimental or blocked.
- Import → persist → real local embed → search → open original → delete works end-to-end; keyword-only fallback works without model.
- Pause/consent and deletion tests pass; no known critical privacy defect. If they fail, disable capture by default and do not mark release ready.
- Final report includes exact build/run/test commands, artifact locations, task status, actual test counts, benchmark results, supported provider/source matrix, unresolved blockers and manual validation steps.

## 12. Required developer commands and documentation

Provide `scripts/bootstrap.sh`, `scripts/build.sh`, `scripts/test.sh`, `scripts/package.sh` with strict shell error handling, no sudo, no destructive global changes. Bootstrap documents Xcode command line tools, Rust stable, Node LTS, dependency installation and optional model setup. Build compiles Rust, generates Swift bindings, links app and builds extension. Test runs all available suites and returns nonzero on failures; report skipped live tests separately. Package produces local `.app` and extension distribution directory; no notarization claims without evidence. README includes onboarding, AX permission troubleshooting, extension registration, model setup, data directory, privacy limits, deletion and uninstall. Document how to add a new provider adapter with a fixture and live validation gate.

## 13. Final instruction to coding agent

Execute T01–T94 now, not merely propose a plan. T42 and T73 are interim checkpoints, not completion. Prioritize P0 manual workspace if optional models or live providers are blocked. Prioritize a complete working vertical slice before optional polish. Use actual tool outputs to resolve dependency/API uncertainty. If running on Linux or without Xcode, build and test portable Rust/TypeScript components and explicitly mark macOS build/live verification blocked; do not present an untested binary as working. Finish with a concise implementation report and the exact next command the developer should run. Do not hide failures or silently expand scope.
