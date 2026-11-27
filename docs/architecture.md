# Architecture

SwiftUI and AppKit present the conversation workspace. Swift calls the Rust library through generated UniFFI bindings on background tasks. A Rust worker owns the live database behind an advisory file lock. SQLite transitions index jobs durably and removes derived FTS and vector rows through tested triggers and transactions.

Finalized messages enter a keyword queue. Once searchable, they wait for a verified local model. ONNX inference uses BGE query instructions and tokenizer-aware chunks. Keyword chunks preserve Unicode scalar offsets without model assets. Completed vector work replaces the older chunks, text index and vectors transactionally. Revision checks prevent stale indexing writes. Search fuses top keyword and vector candidates after provider and date filtering.

Native capture checks Accessibility trust and the foreground process's signed identity before inspecting windows. Native selectors require live verification. Browser scripts run in the extension's isolated content world under a per-conversation grant. The service worker validates the sender and forwards approved snapshots to a separate native host over Chromium's framed standard streams. The host forwards them over an owner-only Unix socket. No HTTP listener is needed.

Boards reference local conversations through many-to-many memberships. Pins and knowledge evidence reference exact message revisions and Unicode scalar offsets. Source edits invalidate relevant derivatives. Confirmed cards have a separate FTS index scoped through board membership. Rediscover uses persisted activity and explicit task state plus local centroids when present. Source deletion removes linked extracted items and their index rows.
