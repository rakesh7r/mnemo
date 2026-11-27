# Capture compatibility

Local inventory checked on November 27, 2026. Version numbers come from installed application bundles. Live capture requires a dedicated synthetic conversation and explicit consent to inspect it.

| Source | Installed version or input | Verified behavior | Live result |
|---|---|---|---|
| ChatGPT native | 26.1120.50957, `com.openai.codex` | Signing identity inventory, synthetic AX role extraction, draft exclusion | Blocked. No consented live AX layout. |
| Claude native | 7.37095.0, `com.anthropic.claudefordesktop` | Signing identity inventory, synthetic AX role extraction, unknown layout rejection | Blocked. No consented live AX layout. |
| Gemini native | No verified native application | Explicit unavailable status | Unavailable |
| ChatGPT, Claude, Gemini web | Chrome 158.0.8127.88 and Brave 157.1.99.57 installed | Synthetic DOM extraction, route stop, browser permission and Unix socket fixtures | Experimental. No live provider session was opened. |
| ChatGPT export | Synthetic `conversations.json` | Active mapping branch, roles, original timestamps and skipped nontext parts | Synthetic contract verified |
| Normalized JSON | Schema 1 | Validation, idempotent import, role and timestamp preservation | Automated |
| Manual paste | User or assistant text with provider selection | Storage, keyword indexing and viewer payload | Automated |
| Codex CLI transcript | Installed 0.171.0 | Fixture parser, scoped watch, source filtering and replay | Actual installed-version transcript unverified |
| Claude Code transcript | Installed 2.1.330 | Fixture parser, source filtering and project-label opt-in | Actual installed-version transcript unverified |

For live validation, use an account and conversation dedicated to synthetic data. Record the provider release, OS and capture source. Check that the selected regular conversation produces explicit user and assistant turns. Test a streaming reply, a later user edit or regenerated answer, a long conversation with virtualization, the provider's private mode, and navigation to a different conversation. Confirm each saved transcript is marked partial when the adapter observed only part of the history. Revoke consent or pause during a reply and verify that clock, route, or generation checks exclude in-flight snapshots. Report each outcome with synthetic counts and identifiers. Keep actual conversation text out of diagnostic output.

The current desktop ChatGPT app combines Chat, Work and Codex. Its bundle identity alone provides no evidence that a window exposes ordinary Chat messages. The native adapter remains disabled until an explicitly authorized test identifies a bounded chat transcript and verifies it excludes other surfaces. [OpenAI desktop app documentation](https://help.openai.com/en/articles/9275200-downloading-the-chatgpt-macos-app).
