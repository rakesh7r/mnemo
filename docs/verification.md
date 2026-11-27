# Workspace verification checkpoint

The T72 build packaged the SwiftUI workspace and Chromium extension in debug and release profiles. The release bundle passed the desktop smoke on Apple Silicon macOS 27.2.1. It targets macOS 14.0. The bundle and native host use ad hoc signatures.

- On the workspace milestone, `scripts/test-offline.sh` passed 43 Rust core tests, one host test, two Swift smoke executables, and 10 Chromium fixture tests. Two benchmark tests are run separately.
- `scripts/smoke-app.sh` passed on the packaged release app. The smoke uses a temporary database and fixture export to verify local import, search, detail, archive, merge, exact excerpts, card changes, Rediscover and deletion.
- Native capture and live browser layout tests still require specifically authorized synthetic sessions. Real BGE inference requires a compatible ONNX Runtime and installed pinned assets. Release checkpoints for these remain open.
- The structured output suite verifies exact citations using a synthetic provider transport. Those checks establish parser and store behavior. Provider inference precision, recall, latency and usage have yet to be measured.

Run `scripts/bootstrap.sh`, `scripts/test-offline.sh`, and `scripts/package.sh release` to reproduce the checkpoint. See the [task ledger](../IMPLEMENTATION_STATUS.md), [performance data](benchmarks.md) and [provider validation matrix](provider-validation.md).
