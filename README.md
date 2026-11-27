# Mnemo

Mnemo is a native macOS workspace for finding AI conversations. The local build supports manual paste, normalized JSON and ChatGPT export import, keyword search, board-scoped retrieval, project boards, source-linked cards and tasks, and Rediscover. Browser capture is experimental and requires a separately installed extension plus explicit app, site and conversation permission.

## Build and run

Use Apple Silicon macOS 14 or newer, Xcode Command Line Tools or full Xcode, Rust stable 1.84.1 or newer, Node 24 LTS, Python 3 and Git. Development and launch verification used macOS 27.2.1 with Command Line Tools.

```sh
scripts/bootstrap.sh
scripts/test.sh
scripts/package.sh release
open dist/release/Mnemo.app
```

`scripts/build.sh` builds the Rust static library, generates Swift bindings, links the SwiftUI application and builds the extension. Set `MNEMO_BUILD_PROFILE=release` for an optimized executable. `scripts/package.sh debug` builds the debug equivalents. Each package includes `Mnemo.app`, `Mnemo.zip`, a bundled native messaging host and an unpacked `extension/` directory. Packages use ad hoc signatures. Developer ID and notarization are outside this local build.

## Import and search

Choose **Import Conversations** from the Mnemo menu or Search empty state. Paste a labeled user message, assistant message or pair, or choose a JSON export and confirm the preview. Supported files are ChatGPT `conversations.json` exports and normalized JSON under 100 MiB. ChatGPT import follows the selected tree branch and reports unsupported entries. For Claude and Gemini, use manual paste or normalized JSON.

```json
{
  "schema_version": 1,
  "conversations": [
    {
      "provider": "claude",
      "source_key": "example-chat",
      "title": "Example",
      "messages": [
        {"source_message_key": "example-turn", "role": "user", "content": "Example text"}
      ]
    }
  ]
}
```

Providers are `chatgpt`, `claude`, `gemini` and `unknown`. Roles are `user`, `assistant` and `unknown`. An optional `created_at` is in UTC milliseconds. Open a search result to read its original text and neighboring turns, copy a message or delete the local conversation.

## Boards and Rediscover

Create a project board and add local conversations from board search or the conversation viewer. Use **Pin Excerpt** on a source message to save an exact passage. Every board has Overview, Conversations, Knowledge, Tasks and Timeline tabs. An original conversation can belong to multiple boards. Confirm a merge to move pins and combine memberships and cards, or archive a board to hide it from active work.

Knowledge cards support ideas, plans, decisions, tasks, questions and notes. Rediscover surfaces saved ideas and plans after 14 days of inactivity and confirmed open tasks. When local vectors are available, it can also suggest similar conversations. Snooze, dismiss and restore suggestions from Rediscover. Generative intelligence defaults to Disabled. Manual cards, board search, timelines and rediscovery remain available.

## CLI transcripts and Ask Board

In **Settings → CLI Transcripts**, choose Codex CLI or Claude Code and open a user-owned JSONL transcript. Review the message count before importing. The optional watcher accepts a selected Codex sessions folder or Claude projects folder, starts only on request, and stops on pause. Include the project folder name only if you want it in the saved title. Conversation settings let you exclude a source from intelligence.

**Ask Board** retrieves board-scoped excerpts locally in Disabled mode. With a user-configured Ollama daemon and installed local model, you can review the exact selected and redacted data before approving an answer, summary or card suggestions. The work queue stores approvals, source revisions, usage attempts and validated results. The daily cap defaults to 10 attempts, including failed attempts. No remote or paid fallback is configured.

## Optional local models and browser capture

- Run `scripts/setup-model.sh --download` and type `download` at the prompt to fetch the pinned BGE-small-en-v1.5 files from BAAI. Use `scripts/setup-model.sh --import DIRECTORY` to verify and install local copies. Obtain a trusted arm64 ONNX Runtime 1.20 library separately, then select both the local model folder and runtime in Settings. Without a model, keyword search remains available. [BGE model and MIT license](https://huggingface.co/BAAI/bge-small-en-v1.5).
- In Google Chrome on macOS, open `chrome://extensions`, enable Developer mode and load the unpacked `dist/release/extension` directory. Copy the extension ID displayed by Chrome. Run the command below, then launch Mnemo, allow browser capture for the provider in Settings, and resume capture. In the extension, allow the specific provider site. Open an ordinary saved conversation and select **Capture This Conversation**. Capture stops on route change, source revocation or pause. [Chrome native messaging documentation](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging).

```sh
scripts/register-native-host.sh EXTENSION_ID "$PWD/dist/release/Mnemo.app/Contents/Helpers/mnemo-native-host"
```

## Verification and data

`scripts/test-offline.sh` runs the automated suites in an IP-network-denied macOS sandbox. Launch smoke uses only synthetic data in a temporary store.

```sh
MNEMO_APP_BINARY="$PWD/dist/release/Mnemo.app/Contents/MacOS/Mnemo" scripts/smoke-app.sh
scripts/benchmark.sh core
scripts/benchmark.sh workspace
scripts/benchmark.sh idle
```

Mnemo keeps its store in `~/Library/Application Support/com.localmemory.mnemo/`. The Settings panel shows aggregate counts and includes local deletion and compaction. See the [privacy notes](docs/privacy.md), [capture matrix](docs/provider-validation.md), [troubleshooting](docs/troubleshooting.md), [benchmarks](docs/benchmarks.md), [provider compliance](docs/provider-compliance.md), [final verification](docs/verification.md), and [task status](IMPLEMENTATION_STATUS.md).
