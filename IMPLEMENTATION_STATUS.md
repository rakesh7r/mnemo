# Implementation status

PARTIAL indicates that an acceptance criterion remains unverified or incomplete. PENDING indicates that no verification has run.

## Environment

- Apple Silicon arm64, macOS 27.2.1 build 26B131, Swift 6.4.2 Command Line Tools SDK, Rust/Cargo 1.84.1, Node 24.18.0, SQLite CLI 3.54.0.
- Full Xcode is unavailable through the active developer directory. Swift Package Manager can target macOS 14 with the Command Line Tools SDK.
- Initial Git working tree was clean and contained requirements and agent guidance only.

| Task | Work | Acceptance criteria | Status | Verification and actual result |
|---|---|---|---|---|
| T01 | Inspect repo, macOS/Xcode/Rust/Node availability; record versions and constraints | Environment report exists; no unrelated files changed | PASS | `git status --short`, `sw_vers`, `swift --version`, `xcodebuild -version`, `rustc --version`, `cargo --version`, `node --version`, `sqlite3 --version`. Recorded above. |
| T02 | Initialize workspace, Swift app project, scripts and pinned dependencies | `cargo check` and Swift project build succeed where toolchain exists | PASS | `CARGO_HOME="$PWD/.cargo-cache" cargo check --manifest-path core/Cargo.toml --locked` and `CLANG_MODULE_CACHE_PATH="$PWD/apps/macos/.build/clang-cache" swift build --package-path apps/macos --manifest-cache none --disable-sandbox` passed. |
| T03 | Define shared types and error codes | Serialization round-trip tests for all providers/roles; invalid enums rejected | PASS | `scripts/test.sh`: 1 Rust test passed; provider and role enum round trips and rejection verified. |
| T04 | Create versioned SQLite migrations | Fresh DB and reopen tests pass; FK enforcement verified | PASS | `scripts/test.sh`: 2 Rust tests passed; migration persisted on reopen, foreign key rejected an orphan, and database mode was 0600. |
| T05 | Implement conversation/message CRUD | Insert/read/update/delete integration test passes | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 3 tests passed; raw Unicode/Markdown, revision increment, stable ID and cascade deletion verified. |
| T06 | Implement snapshot validation | Reject oversized, malformed and disallowed-origin fixtures | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 4 tests passed; oversized and malformed events and disallowed origins rejected; URL query and fragment removed. |
| T07 | Implement identity reconciliation | Replay same snapshot 10 times yields same row counts; repeated identical turns remain distinct | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 5 tests passed; ten replays preserved row counts and repeated identical turns retained independent IDs. Partial reconciliation is tracked in T08. |
| T08 | Handle streaming, revisions and partial snapshots | 20 incremental updates produce one message; partial snapshot preserves older turns | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 6 tests passed; 20 incremental versions retained one answer ID and older turns. Ambiguous unkeyed turns are retained as partial records; reordered anonymous fragments are unresolved. |
| T09 | Implement persistent indexing queue | Crash/restart simulation recovers pending job; stale revision rejected | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 7 tests passed; interrupted job recovered on reopen, stale write closure never ran, retry observed backoff and deletion removed queued work. |
| T10 | Implement tokenizer-aware chunker | Unicode, code, empty and long-text tests; no chunk exceeds limit | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 8 tests passed; real WordPiece tokenizer code with synthetic vocabulary verified 384-token bound, overlap and Unicode scalar offsets. BGE assets are tracked in T13. |
| T11 | Implement FTS5 indexing/search | Exact error string and keyword fixtures retrieved; deletion removes results | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 9 tests passed; FTS keywords, title matching, literal code and edit/delete invalidation verified. |
| T12 | Implement sqlite-vec index | Known-vector nearest-neighbor and deletion tests pass | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 10 tests passed; cosine nearest-neighbor order, invalid input and cascade removal verified using known 384-dimensional vectors. |
| T13 | Implement model setup and checksum validation | Missing/corrupt model handled; real model produces finite normalized 384-vector if available | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 11 tests passed. `bash -n scripts/setup-model.sh` passed; importing corrupt assets failed as expected. Real model inference remains unverified because model assets and a compatible ONNX runtime are absent. |
| T14 | Implement background embedding worker | Batch job persists vectors; retry/cancel/restart tests pass | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 12 tests passed. Synthetic model transport verified batch commit, keyword availability, cancellation and restart; queue retry verified in T09. Production ONNX execution remains gated by T13. |
| T15 | Implement hybrid ranking and filters | Fixture relevant result in top 3; filters never return excluded provider/date | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 13 tests passed; 55-conversation fixture verifies pre-limit provider/date filtering for keyword and vector results. This used synthetic vectors. |
| T16 | Expose Rust core through UniFFI | Swift integration test inserts snapshot and retrieves result | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 13 Rust tests and Swift UniFFI capture/search/detail smoke passed. `scripts/build.sh` linked macOS 14-targeted Swift executable. Runtime was macOS 27.2.1. |
| T17 | Implement consent settings and pause generation | Capture rejected before consent and after pause, including in-flight event | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 14 Rust tests and Swift smoke passed. Consent, pause, restart, obsolete generations and mismatched sources tested. |
| T18 | Build AX permission and discovery service | Permission denied/revoked handled without crash; no collection when denied | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 14 Rust tests and both Swift smoke suites passed. Permission-denied and revoked fixtures performed no app inspection. `PlistBuddy` and `codesign -dv` identified ChatGPT 26.1120.50957 and Claude 7.37095.0. Live AX permission testing remains in T38. |
| T19 | Build bounded AX tree inspector and observer | Synthetic tree traversal limits tested; diagnostic output contains no chat text | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 14 Rust tests and two Swift smoke suites passed. Synthetic tree fixtures verified node, depth and time limits and text-free diagnostics; live AX notifications remain unverified. |
| T20 | Implement ChatGPT native adapter | Synthetic fixture extracts roles/text; actual app test recorded PASS or BLOCKED | BLOCKED | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: ChatGPT synthetic roles and draft exclusion passed. No consented live tree was inspected, so no live layout is enabled. Use manual/import path once T24 is complete. |
| T21 | Implement Claude native adapter | Same fixture/live gate as T20; unsupported structure fails safely | BLOCKED | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: Claude synthetic roles and unknown-layout rejection passed. No consented live tree was inspected, so no live layout is enabled. |
| T22 | Implement Gemini native adapter/discovery | Verified app/PWA capability or explicit unavailable status; fixture tests pass | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 14 Rust tests and both Swift smoke suites passed. Gemini returns explicit native unavailable status without reading the Accessibility tree. Browser capability is tracked in T35/T38. |
| T23 | Wire native capture scheduler | Foreground-only, debounce, stop and streaming tests pass | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: Native polling, debounce and streaming fixtures passed; foreground and permission rechecked at dispatch. Live scheduler/observer gating remains blocked on verified provider layouts. |
| T24 | Implement normalized JSON and manual import | Preview/import/reimport tests show stable counts; invalid file rejected | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 15 Rust tests and both Swift smoke suites passed. Preview counts, replay, invalid input, cancellation and manual role labeling verified. Import controls are tracked in T29. |
| T25 | Implement ChatGPT export parser | Active branch fixture imported correctly; unsupported parts reported | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh`: 16 Rust tests and both Swift smoke suites passed. Synthetic ChatGPT mapping fixture kept the active branch, counted nontext parts and preserved nullable dates. |
| T26 | Build menu bar app and onboarding | Launch, consent, permission state, pause and quit smoke test | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/smoke-app.sh` passed in the desktop session using a temporary store. Permission states covered by Swift fixtures. Capture providers remain gated pending live validation. |
| T27 | Build search window and result list | Query, filters, keyboard navigation and empty/error states work | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/smoke-app.sh`: app launched; empty results, keyword fallback and provider/date data contract passed. SwiftUI keyboard navigation and view states compile; interactive keyboard verification remains unrun. |
| T28 | Build conversation detail | Original text/roles preserved; copy and validated source link work | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/smoke-app.sh`: app built and launched; detail decoded raw role/text and accepted only the approved fixture URL. Copy uses original text; interactive pasteboard verification remains unrun. |
| T29 | Build settings, diagnostics and import UI | All controls connected to real core actions; no placeholder buttons | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/smoke-app.sh`: built and launched; file preview/commit and sanitized index counts passed through Swift. Manual paste exercised in the same smoke. Model picker wiring compiles; live activation remains gated on T13. |
| T30 | Implement deletion/reindex controls | Deleted conversation absent from all tables/indexes; stale job cannot recreate it | PASS | `CARGO_HOME="$PWD/.cargo-cache" cargo test --manifest-path core/Cargo.toml --locked`: 17 tests passed. `scripts/smoke-app.sh` also passed. Rebuild and database replacement remove indexes and stale jobs; reset leaves capture paused after reopen. |
| T31 | Implement global shortcut and optional login item | Shortcut opens search; conflict handled; login disabled by default | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/smoke-app.sh`: shortcut defaults and disabled preference persistence passed with temporary preferences; optional login defaults off. System hotkey dispatch/conflict and login registration remain unverified. |
| T32 | Scaffold MV3 extension with provider consent | Extension builds; no host permission until user enables provider | PASS | `npm --prefix browser-extension test`: TypeScript built and 1 manifest test passed. Host permissions are individually optional; no persistent content scripts or incognito capture. |
| T33 | Implement ChatGPT DOM adapter | Synthetic DOM + mutation + route change tests pass | PASS | `npm --prefix browser-extension test`: 3 tests passed. ChatGPT synthetic DOM verified explicit roles, exclusions, MutationObserver debounce/finalization and SPA route stop. Live validation is tracked in T38. |
| T34 | Implement Claude DOM adapter | Same tests; unknown DOM fails safely | PASS | `npm --prefix browser-extension test`: 5 tests passed. Claude synthetic fixtures covered explicit roles, draft/unknown-layout exclusion, mutations, stabilization and route stop. Live validation is tracked in T38. |
| T35 | Implement Gemini DOM adapter | Same tests; unknown DOM fails safely | PASS | `npm --prefix browser-extension test`: 7 tests passed. Gemini synthetic fixtures covered identified roles, unknown-layout rejection, mutations, stabilization and route stop. Live validation is tracked in T38. |
| T36 | Implement native host and socket transport | Valid event reaches core; invalid/oversized sender payload rejected | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh` and `scripts/build.sh` passed with Unix socket access. 18 core tests, 1 host test, two Swift smoke suites and 7 extension tests passed. Wrong sender, invalid frame and oversized payload rejected. Managed sandbox blocks AF_UNIX bind. |
| T37 | Integrate extension pause/private rules and source arbitration | Incognito/paused events rejected; no duplicate verified session | PASS | `CARGO_HOME="$PWD/.cargo-cache" scripts/test.sh` and `scripts/build.sh` passed with Unix socket access. 10 extension tests covered non-incognito sender checks, route ownership and pre-read permission. Socket tests verified replay deduplication, pause and exclusive source selection. |
| T38 | Run real provider validation | Record installed versions, full/partial capture, streaming, edits, long chats; mark unavailable apps BLOCKED | BLOCKED | `PlistBuddy`, `codesign -dv`, and `date -u` recorded installed app metadata. No authorized synthetic live sessions or Accessibility grant were available. See `docs/provider-validation.md` for the per-provider matrix and live test procedure. |
| T39 | Run offline and security tests | After model setup, search/index succeeds offline; no outbound application requests; logs sanitized | PARTIAL | `CARGO_HOME="$PWD/.cargo-cache" scripts/test-offline.sh`: IP outbound deny rule probed successfully. 19 core, 1 host, two Swift smoke suites and 10 extension tests passed while network-denied. Exclusive DB worker verified. Offline inference with real model and runtime remains unverified. |
| T40 | Run performance benchmark | Record dataset, hardware, p50/p95, memory and idle CPU against targets below | PENDING | — |
| T41 | Package debug/release app and extension | Reproducible `.app` and extension bundle built on supported host; signing status documented | PENDING | — |
| T42 | Write README, privacy, troubleshooting and final report | Fresh setup instructions, commands, test results, provider matrix and limitations complete | PENDING | — |
| T43 | Add board migrations | Existing v1 DB upgrades without losing chats; fresh DB works | PENDING | — |
| T44 | Board CRUD and archive | Create/rename/archive/restore persists after restart | PENDING | — |
| T45 | Conversation membership | One chat belongs to two boards; unpin leaves source intact | PENDING | — |
| T46 | Excerpt pins | Unicode offsets resolve exactly; edited source invalidates pin | PENDING | — |
| T47 | Board merge/delete | Union preserves memberships; deleting board preserves chats | PENDING | — |
| T48 | Manual knowledge cards | All six kinds persist and edit correctly | PENDING | — |
| T49 | Task lifecycle | Only confirmed tasks enter open list; completion survives restart | PENDING | — |
| T50 | Source evidence validation | Invalid IDs, revisions and spans rejected | PENDING | — |
| T51 | Board-scoped hybrid search | Results never leak from another board; manual notes searchable | PENDING | — |
| T52 | Conversation centroid generation | Deterministic normalized vectors; no mixed model dimensions | PENDING | — |
| T53 | Cluster suggestions | Labeled fixture with three related chats yields suggestion; unrelated fixture excluded | PENDING | — |
| T54 | Suggestion review and suppression | Accept creates board once; dismiss persists; near-duplicate suppressed | PENDING | — |
| T55 | Provider abstraction and Disabled mode | Missing provider handled; no generation or network when disabled; manual workspace works | PENDING | — |
| T56 | Extraction job worker | Cancel/restart/revision race tests pass | PENDING | — |
| T57 | Structured extraction parser | Malformed JSON, fabricated quote and injection fixtures rejected or safely treated as data | PENDING | — |
| T58 | Extraction contract validation | Run 20 synthetic windows through test transport; report validation results separately from real inference; live evaluation at T91 | PENDING | — |
| T59 | Review and correction workflow | Reject/confirm/edit persists; rerun does not overwrite correction | PENDING | — |
| T60 | Source-backed summaries | Each generated bullet resolves evidence; edits invalidate summary | PENDING | — |
| T61 | Timeline query | Stable ordering and unknown-date labels verified | PENDING | — |
| T62 | Rediscover dormant items | Fixed-clock tests at 13/14/15 days; archived items excluded | PENDING | — |
| T63 | Rediscover tasks and related chats | Only confirmed open tasks; similarity threshold and exclusion tests pass | PENDING | — |
| T64 | Snooze and dismiss | Suppression persists; snooze expires using fixed clock; restore works | PENDING | — |
| T65 | Workspace sidebar and navigation | Search, Boards, Rediscover, Settings reachable by keyboard | PENDING | — |
| T66 | Boards list and detail UI | Create/pin/merge/archive and all tabs use real core data | PENDING | — |
| T67 | Knowledge review and tasks UI | Confirm/reject/edit/source navigation and task status work | PENDING | — |
| T68 | Rediscover UI | Open/pin/snooze/dismiss update persisted state; empty states work | PENDING | — |
| T69 | Derived-data deletion | Source delete removes all derived text/indexes; stale workers cannot recreate it | PENDING | — |
| T70 | End-to-end workspace test | Import three providers → search → board → card → rediscover → restart → delete | PENDING | — |
| T71 | Workspace performance and privacy | Benchmark 100 boards/10k chunks; offline core and Disabled mode have no outbound requests | PENDING | — |
| T72 | Rebuild and package complete workspace | Full app/core/extension tests and packaging rerun; artifacts recorded | PENDING | — |
| T73 | Final documentation and report | Updated README, architecture, model licenses, provider policy limitations, task status and exact run commands | PENDING | — |
| T74 | Review provider policies and installed CLI versions | Dated compliance matrix; ambiguous integrations blocked | PENDING | — |
| T75 | Add CLI source kinds and migration | Existing chats preserved; CLI source filters round-trip | PENDING | — |
| T76 | Implement Codex transcript parser | Synthetic partial/rotated JSONL fixtures; replay idempotent | PENDING | — |
| T77 | Implement Claude Code transcript parser | Same checks; unknown events ignored safely | PENDING | — |
| T78 | Implement scoped transcript watcher | Pause/revoke and directory escape tests pass | PENDING | — |
| T79 | Exclude Mnemo sessions | Generated session never re-ingested; unknown identity fails closed | PENDING | — |
| T80 | Implement provider discovery and health | Missing, unsupported, auth-required and policy-blocked fixtures pass | PENDING | — |
| T81 | Implement bounded subprocess transport | Timeout, cancellation, output cap and no shell interpolation tests pass | PENDING | — |
| T82 | Implement Codex app-server adapter | Protocol fixtures pass; live auth and inference separately recorded | PENDING | — |
| T83 | Implement Claude policy gate | Consumer subscription inference disabled absent documented permission; no credential access | PENDING | — |
| T84 | Implement optional Ollama adapter | Loopback-only and cloud model rejection tests; missing runtime handled | PENDING | — |
| T85 | Implement consent and payload preview | No remote call before approval; cross-provider and revocation tests pass | PENDING | — |
| T86 | Implement secret filtering | Known synthetic keys redacted; excluded sources never transmitted | PENDING | — |
| T87 | Persist intelligence queue and cache | Restart, deduplication, stale revision and cancellation tests pass | PENDING | — |
| T88 | Implement usage limits and retry policy | 11th daily attempt blocked at default budget; no paid fallback | PENDING | — |
| T89 | Build intelligence and CLI settings UI | Provider status, consent, queue, cancel and directory selection functional | PENDING | — |
| T90 | Implement Ask Board | Only scoped excerpts retrieved; invalid citations rejected; Disabled fallback works | PENDING | — |
| T91 | Validate real provider extraction | 20 synthetic windows evaluated on authorized available provider; report precision/recall, latency and usage or BLOCKED | PENDING | — |
| T92 | Run adversarial integration tests | Injection cannot trigger tools, filesystem access or capture loop; unsupported isolation blocks provider | PENDING | — |
| T93 | Run full offline/remote lifecycle tests | Offline core no outbound; approved synthetic remote job only; deletion/revocation prevents stale writes | PENDING | — |
| T94 | Final build, package and report | All suites rerun; actual artifacts, task status, policy matrix, costs/limits and blockers documented | PENDING | — |
