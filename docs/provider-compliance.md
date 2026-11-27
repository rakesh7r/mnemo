# Intelligence provider compliance

Reviewed November 27, 2026 UTC. Installed versions are inventory only. No login, token extraction, generation, or billing check was performed.

| Provider | Installed inventory | Authentication and policy | Mnemo release gate |
|---|---|---|---|
| Disabled | Built in | No authentication or network | Available |
| Codex CLI | 0.171.0 | OpenAI documents managed app-server authentication for qualifying local or open-source integrations and recommends Sign in with ChatGPT. The documented token-sharing flow uses a separate application-authorized OAuth token. An installed CLI or a model catalog does not prove entitlement. | Transcript ingestion has fixture coverage and is independent of authentication. Generation blocked until authorization, tool isolation, paid-fallback prevention and live inference are verified. |
| Claude Code | 2.1.330 | Anthropic directs third-party inference integrations to API keys or supported cloud providers and prohibits routing consumer subscription requests on behalf of users. | Transcript ingestion has fixture coverage and is independent of authentication. Consumer subscription inference blocked. |
| Ollama | macOS application 0.40.17 | Local API can run with cloud functionality disabled. Models have independent licenses. | Optional loopback-only mode, with explicit local configuration and installed model checks. Real generation requires verification. |
| Direct API | No integration configured | Provider key and separate billing would require separate opt-in. | Disabled. No paid fallback. |

- Codex protocol and authentication. [App-server](https://learn.chatgpt.com/docs/app-server), [Sign in with ChatGPT and app-server](https://developers.openai.com/siwc/token-sharing-open-source/codex-app-server), [rollout serialization examples](https://github.com/openai/codex/blob/main/codex-rs/app-server/tests/common/rollout.rs).
- Claude Code terms and local transcript paths. [Legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [hook input and transcript paths](https://code.claude.com/docs/en/hooks#common-input-fields).
- Ollama local setup and cloud disablement. [Ollama local FAQ](https://docs.ollama.com/faq#how-do-i-disable-ollamas-cloud-features).

Production code must not invoke login automatically, read CLI credential files, reuse cookies, automatically purchase credits, or use an unrelated billing route. A user-selected transcript can be read without granting permission to send it back to its origin provider or anywhere else.

## Live extraction evaluation

The read-only Ollama version probe at `127.0.0.1:11434/api/version` returned connection refused on the test Mac. No daemon was started, no model was pulled, and no prompt or credential was sent. Codex and Claude Code generation remained blocked. There are no live precision, recall, latency, or usage results.

For a future authorized run, use the 20 synthetic windows in `fixtures/extraction-windows.json` with a user-selected local model. Record the exact runtime and model, the number of validated citations, precision and recall per card kind, unsupported claims, p50/p95 latency, and reported token usage. Run the synthetic contract and citation tests independently so fixture validation remains separate from live model behavior.
