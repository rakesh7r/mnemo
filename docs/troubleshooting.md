# Troubleshooting

## Local search

**No matches.** An import initially appears in recent conversations. Index jobs then make its finalized messages searchable. Review the counts in Settings and try Rebuild Index if jobs have failed. Exact punctuation-heavy strings are searched literally. Model setup is optional.

**Model won’t load.** Use the pinned `model.onnx` and `tokenizer.json`, then choose an installed, trusted Apple Silicon ONNX Runtime 1.20 library. The importer checks both assets against the publisher's pinned revision. Runtime inference is listed separately in the task status.

**Database unavailable.** Quit other Mnemo instances first. A non-owner directory, permissive database file or symlink causes the app to reject the store. Use your original database path and verify owner permissions before modifying any files.

## Capture

**Accessibility permission needed.** Request access through the Settings panel, then use **System Settings → Privacy & Security → Accessibility** to review the grant. The grant is specific to the installed app. Re-signing or moving a development build can require a fresh grant. Native conversation layouts are currently disabled pending provider validation. Manual paste and import work without an Accessibility grant.

**Extension says capture unavailable.** Launch the same packaged Mnemo app whose native host is registered. Confirm the Chrome extension ID matches the registration and that Mnemo allows that provider and is unpaused. Use a regular saved HTTPS conversation with no route query or fragment, then click **Capture This Conversation**. The extension stops when the approved route changes. A changed provider layout may yield an empty snapshot.

**Replacing an unpacked extension.** Chrome can assign a different ID when the extension path changes. Compare the new ID with `~/Library/Application Support/com.localmemory.mnemo/browser-extension-id`. Registration refuses to overwrite a different ID or executable mapping. Remove the old Mnemo registration explicitly before registering a replacement.

## Developing provider adapters

Add a separate extractor under `browser-extension/src/adapters/` or `apps/macos/Sources/Mnemo/`. Require a verified origin or signed native identity, an identified transcript, and explicit role markers. Add synthetic fixtures covering hidden or editable content, unknown layout, streaming and route or window transitions. Run the live validation checklist on specifically authorized synthetic data before advertising compatibility.
