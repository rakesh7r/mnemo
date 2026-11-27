# Privacy and local storage

Capture starts paused. Browser capture requires three separate choices. First enable the browser source for the provider in Mnemo. Then grant the extension access to the provider's site and select a regular conversation for capture. The extension checks the active tab, exact route, consent generation and provider before it reads conversation DOM or forwards a snapshot. Private/temporary layouts are excluded where detectable. Select ordinary conversations explicitly because provider layouts and indicators can change.

Conversation text, keyword index, vectors, capture settings and jobs are stored in owner-only SQLite files. Mnemo uses a single database worker and a socket restricted to the local account. The application has no analytics, browser-cookie access or private provider API integration. The optional model installer contacts Hugging Face only on explicit download. Mnemo loads verified model assets and a runtime selected by the user from local files.

SQLite stores plaintext. Enable FileVault if you want full-volume protection for stored files when the Mac is locked or shut down. A compromised operating system or another process already running as your account can bypass the protection of owner-only permissions. [Apple Platform Security FileVault documentation](https://support.apple.com/guide/security/volume-encryption-with-filevault-sec4c6dc1b6e/web).

Deleting a conversation removes its local messages, chunks, keyword rows, vectors and jobs. Delete All pauses capture, revokes source choices and replaces the SQLite store. Model files stay on disk. Compact Storage rewrites the live database and checkpoints its write-ahead log. SSD wear-leveling, snapshots and backups can retain earlier copies. Delete the original export separately if you wish to remove it.

To uninstall, quit Mnemo, turn off its login item if enabled, remove the app and disable its browser extension. Remove the Mnemo native messaging manifest from Chrome and the Mnemo support folder only if you want to delete registrations, models and local data.
