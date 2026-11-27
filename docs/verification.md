# Workspace verification checkpoint

The T72 build packaged the SwiftUI workspace and Chromium extension in debug and release profiles. The release bundle passed the desktop smoke on Apple Silicon macOS 27.2.1. It targets macOS 14.0. The bundle and native host use ad hoc signatures.

- On the workspace milestone, `scripts/test-offline.sh` passed 43 Rust core tests, one host test, two Swift smoke executables, and 10 Chromium fixture tests. Two benchmark tests are run separately.
- `scripts/smoke-app.sh` passed on the packaged release app. The smoke uses a temporary database and fixture export to verify local import, search, detail, archive, merge, exact excerpts, card changes, Rediscover and deletion.
- Native capture and live browser layout tests still require specifically authorized synthetic sessions. Real BGE inference requires a compatible ONNX Runtime and installed pinned assets. Release checkpoints for these remain open.
- The structured output suite verifies exact citations using a synthetic provider transport. Those checks establish parser and store behavior. Provider inference precision, recall, latency and usage have yet to be measured.

Run `scripts/bootstrap.sh`, `scripts/test-offline.sh`, and `scripts/package.sh release` to reproduce the checkpoint. See the [task ledger](../IMPLEMENTATION_STATUS.md), [performance data](benchmarks.md) and [provider validation matrix](provider-validation.md).

## Final local build

Run on Apple Silicon macOS with Xcode Command Line Tools or full Xcode.

```sh
scripts/bootstrap.sh
scripts/test-offline.sh
scripts/package.sh debug
scripts/package.sh release
MNEMO_APP_BINARY="$PWD/dist/debug/Mnemo.app/Contents/MacOS/Mnemo" scripts/smoke-app.sh
MNEMO_APP_BINARY="$PWD/dist/release/Mnemo.app/Contents/MacOS/Mnemo" scripts/smoke-app.sh
```

The final IP-denied suite passed 60 Rust core tests, one Rust native-host test, two Swift smoke executables, and 10 TypeScript extension tests. Two Rust benchmarks have dedicated commands and are skipped by the regular suite. The host provided Swift Command Line Tools, without the full Xcode XCTest runner. Swift verification used standalone fixture and app smoke executables.

Package output includes `dist/release/Mnemo.app`, `dist/release/Mnemo.zip`, and `dist/release/extension/`. Corresponding debug assets live in `dist/debug/`. The app targets macOS 14.0 and launch verification used macOS 27.2.1. The final bundles have local ad hoc signatures.

Supported offline workflows include JSON and fixture-validated CLI transcript import, keyword retrieval, source viewing, project boards, exact revision-linked excerpts, manual cards and tasks, Rediscover, and Ask Board source lookup. The model pipeline is implemented with pinned BGE files and an explicitly selected ONNX Runtime. Real BGE inference and its performance were unverified on this host. Benchmarks report retrieval with synthetic vectors separately from keyword mode.

Provider compatibility remains conditional. Native Accessibility layouts are disabled pending live validation. Browser and CLI parsing results are fixture-based. Codex and Claude Code generation remain policy- or isolation-blocked. The Ollama adapter targets installed local models, uses per-request approval and has no paid fallback. No daemon was available for authorized live inference and no generation charges occurred. Automated UI smoke covers data flows. Interactive keystrokes, system login registration and other desktop gestures still need manual validation.

See the [capture matrix](provider-validation.md), [intelligence compatibility and cost controls](provider-compliance.md), and [task ledger](../IMPLEMENTATION_STATUS.md) for individual gates and actual commands.

Archive SHA-256 from the final build

- Release: `44aad41ee756f62c203aa84cca330ebae6fde20dcbf3a767329d6fa8e793b9f9`
- Debug: `42ad2f5a655909473023a94fbc8e5b5e65bf32388e8c766bfef6ff66f793580d`
