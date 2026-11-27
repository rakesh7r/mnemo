import Foundation
import SwiftUI

struct CapturePolicy: Decodable {
    var generation: UInt64 = 0
    var paused = true
    var sources: [String: String] = [:]
}

enum WorkspaceDestination: String, Hashable {
    case search = "Search"
    case boards = "Boards"
    case rediscover = "Rediscover"
    case settings = "Settings"
}

@MainActor
final class Workspace: ObservableObject {
    let launcher = LauncherSettings()
    @Published private(set) var core: MnemoCore?
    @Published private(set) var browserAvailable = false
    private var browserServer: BrowserServer?
    @Published private(set) var consent = CapturePolicy()
    @Published private(set) var captureBusy = false
    @Published var error: String?
    @Published var cliWatcher: CliWatcher?
    @Published var boardID: String?
    @Published var showsImport = false
    @Published var searchRevision = 0
    @Published var destination: WorkspaceDestination? = .search
    @Published private(set) var permission = AXDiscovery.system.trusted()

    func start() async {
        guard core == nil else { return }
        do {
            let path = try Self.storePath()
            let opened = try await Self.background { try MnemoCore.open(path: path) }
            consent = try await Self.background { try Self.decode(CapturePolicy.self, opened.captureConsent()) }
            core = opened
            if !ProcessInfo.processInfo.arguments.contains("--smoke-launch") {
                let directory = URL(fileURLWithPath: path).deletingLastPathComponent().path
                browserServer = try? await Self.background { try opened.startBrowserBridge(directory: directory) }
                browserAvailable = browserServer != nil
            }
            if ProcessInfo.processInfo.arguments.contains("--benchmark-idle") {
                guard browserAvailable, consent.paused else { exit(1) }
                print("Idle benchmark started with capture paused.")
                fflush(stdout)
                DispatchQueue.main.asyncAfter(deadline: .now() + 60) {
                    print("Idle benchmark completed after 60 seconds.")
                    fflush(stdout)
                    NSApplication.shared.terminate(nil)
                }
            }
            await runLaunchSmokeIfRequested(opened)
        } catch {
            self.error = "Mnemo couldn’t open its local database."
        }
    }

    func setPaused(_ paused: Bool) async {
        if paused { cliWatcher?.stop(); cliWatcher = nil }
        await updatePolicy { try $0.setCapturePaused(paused: paused) }
    }

    func selectSource(_ source: String?, provider: NativeProvider) async {
        await updatePolicy { try $0.setCaptureSource(provider: provider.rawValue, source: source) }
    }

    func deleteAll() async throws {
        cliWatcher?.stop()
        cliWatcher = nil
        guard let core, !captureBusy else { return }
        captureBusy = true
        defer { captureBusy = false }
        consent = try await Self.background { try Self.decode(CapturePolicy.self, core.deleteAll()) }
        searchRevision += 1
    }

    func requestPermission() {
        permission = AXDiscovery.promptForPermission()
    }

    func refreshPermission() {
        permission = AXDiscovery.system.trusted()
    }

    private func updatePolicy(_ update: @escaping @Sendable (MnemoCore) throws -> String) async {
        guard let core, !captureBusy else { return }
        captureBusy = true
        defer { captureBusy = false }
        do {
            consent = try await Self.background { try Self.decode(CapturePolicy.self, update(core)) }
        } catch {
            self.error = "Mnemo couldn’t save the capture settings."
        }
    }

    nonisolated static func background<T: Sendable>(_ run: @escaping @Sendable () throws -> T) async throws -> T {
        try await Task.detached(priority: .userInitiated, operation: run).value
    }

    nonisolated static func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
        try JSONDecoder().decode(type, from: Data(json.utf8))
    }

    private static func storePath() throws -> String {
        if ProcessInfo.processInfo.arguments.contains("--smoke-launch")
            || ProcessInfo.processInfo.arguments.contains("--benchmark-idle") {
            guard let path = ProcessInfo.processInfo.environment["MNEMO_SMOKE_DB"] else {
                throw CocoaError(.fileNoSuchFile)
            }
            return path
        }
        let directory = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                                    appropriateFor: nil, create: true)
        return directory.appendingPathComponent("com.localmemory.mnemo/store.sqlite").path
    }

    private func runLaunchSmokeIfRequested(_ core: MnemoCore) async {
        guard ProcessInfo.processInfo.arguments.contains("--smoke-launch") else { return }
        do {
            guard consent.paused, consent.sources.isEmpty else { throw CocoaError(.fileReadUnknown) }
            try await Self.background {
                _ = try core.setCaptureSource(provider: "chatgpt", source: "browser")
                _ = try core.setCapturePaused(paused: false)
                _ = try core.setCapturePaused(paused: true)
                let empty = try Self.decode(SearchPage.self, core.search(
                    text: "", provider: nil, from: nil, before: nil, offset: 0
                ))
                guard empty.results.isEmpty else { throw CocoaError(.fileReadUnknown) }
                let id = try core.pasteConversation(
                    provider: "gemini", title: "Launch fixture", user: "Synthetic keyword checkpoint", assistant: ""
                )
                let found = try Self.decode(SearchPage.self, core.search(
                    text: "", provider: "gemini", from: 0, before: nil, offset: 0
                ))
                let excluded = try Self.decode(SearchPage.self, core.search(
                    text: "", provider: "claude", from: nil, before: nil, offset: 0
                ))
                guard found.results.first?.conversation_id == id, excluded.results.isEmpty,
                      found.mode == "keyword_only" else { throw CocoaError(.fileReadUnknown) }
                let detail = try Self.decode(ConversationDetail.self, core.conversation(id: id))
                guard detail.messages.first?.content == "Synthetic keyword checkpoint",
                      detail.messages.first?.label == "User", detail.conversation.link == nil
                else { throw CocoaError(.fileReadUnknown) }
                let safe = ConversationDetail.Source(id: "fixture", title: "Fixture", provider: "chatgpt",
                    source_url: "https://chatgpt.com/c/local-fixture", created_at: nil, captured_at: 0)
                let unsafe = ConversationDetail.Source(id: "fixture", title: "Fixture", provider: "chatgpt",
                    source_url: "https://chatgpt.com.evil.test/c/local-fixture", created_at: nil, captured_at: 0)
                guard safe.link != nil, unsafe.link == nil else { throw CocoaError(.fileReadUnknown) }
                guard let path = ProcessInfo.processInfo.environment["MNEMO_SMOKE_IMPORT"] else {
                    throw CocoaError(.fileNoSuchFile)
                }
                let preview = try Self.decode(ImportPreview.self, core.previewImport(path: path))
                let imported = try core.importConversations(path: path, fingerprint: preview.fingerprint)
                let diagnostics = try Self.decode(Diagnostics.self, core.diagnostics())
                guard preview.messages == 2, preview.skipped == 1, imported == 1,
                      diagnostics.conversations == 2, diagnostics.messages == 3, !diagnostics.model_loaded
                else { throw CocoaError(.fileReadUnknown) }
                try core.deleteConversation(id: id)
                let remaining = try Self.decode(Diagnostics.self, core.diagnostics())
                guard remaining.conversations == 1 else { throw CocoaError(.fileReadUnknown) }
                try core.reindex()
                let reset = try Self.decode(CapturePolicy.self, core.deleteAll())
                let cleared = try Self.decode(Diagnostics.self, core.diagnostics())
                guard reset.paused, reset.sources.isEmpty, cleared.conversations == 0,
                      cleared.messages == 0, cleared.vectors == 0, cleared.embedding_jobs == 0
                else { throw CocoaError(.fileReadUnknown) }
            }
            let board = try await workspaceAction(core, [
                "action": "create", "title": "Synthetic roadmap", "description": "", "color": "blue",
            ])
            let library = try await Self.background {
                try Self.decode(BoardLibrary.self, core.boardLibrary(archived: false))
            }
            let rediscovery = try await Self.background {
                try Self.decode(RediscoveryResponse.self, core.rediscover())
            }
            guard board != nil, library.boards.first?.id == board, rediscovery.items.tasks.isEmpty else {
                throw CocoaError(.fileReadUnknown)
            }
            guard let board else { throw CocoaError(.fileReadUnknown) }
            let chat = try await Self.background {
                try core.pasteConversation(provider: "claude", title: "Board source", user: "🧪 fixture", assistant: "")
            }
            _ = try await workspaceAction(core, ["action": "membership", "board": board,
                                                 "conversation": chat, "included": true])
            let message = try await Self.background {
                try Self.decode(ConversationDetail.self, core.conversation(id: chat)).messages[0]
            }
            let span = SourceSpan(message_id: message.id, revision: message.revision, start_offset: 0, end_offset: 1)
            _ = try await workspaceAction(core, ["action": "pin", "board": board, "span": span.payload])
            let target = try await workspaceAction(core, [
                "action": "create", "title": "Merge destination", "description": "", "color": "green",
            ])
            guard let target else { throw CocoaError(.fileReadUnknown) }
            _ = try await workspaceAction(core, ["action": "merge", "source": board, "target": target, "confirmed": true])
            let details = try await Self.background { try Self.decode(BoardDetails.self, core.boardDetail(id: target)) }
            let archived = try await Self.background { try Self.decode(BoardLibrary.self, core.boardLibrary(archived: true)) }
            guard details.pins.first?.text == "🧪", details.pins.first?.conversation_id == chat,
                  details.conversations.first?.id == chat, details.overview.pin_count == 1,
                  !details.timeline.isEmpty, archived.boards.first?.id == board else {
                throw CocoaError(.fileReadUnknown)
            }
            let task = try await workspaceAction(core, ["action": "add_item", "board": target,
                                                         "kind": "task", "title": "Fixture task", "body": "Initial"])
            guard let task else { throw CocoaError(.fileReadUnknown) }
            _ = try await workspaceAction(core, ["action": "edit_item", "board": target, "item": task,
                                                 "title": "Fixture task", "body": "Edited"])
            _ = try await workspaceAction(core, ["action": "add_evidence", "board": target, "item": task, "span": span.payload])
            _ = try await workspaceAction(core, ["action": "task", "board": target, "item": task, "state": "done"])
            let changed = try await Self.background { try Self.decode(BoardDetails.self, core.boardDetail(id: target)) }
            let evidence = try await Self.background {
                try Self.decode([CardEvidence].self, core.knowledgeEvidence(board: target, item: task))
            }
            guard changed.tasks.first?.task_state == "done", changed.tasks.first?.body == "Edited",
                  evidence.first?.quote == "🧪", evidence.first?.conversation_id == chat
            else { throw CocoaError(.fileReadUnknown) }
            _ = try await workspaceAction(core, ["action": "task", "board": target, "item": task, "state": "open"])
            let visible = try await Self.background { try Self.decode(RediscoveryResponse.self, core.rediscover()) }
            guard let open = visible.items.tasks.first, open.item_id == task else { throw CocoaError(.fileReadUnknown) }
            _ = try await workspaceAction(core, ["action": "suppress", "fingerprint": open.fingerprint, "days": 7])
            let hidden = try await Self.background { try Self.decode(RediscoveryResponse.self, core.rediscover()) }
            guard hidden.items.tasks.isEmpty, hidden.suppressed.first?.fingerprint == open.fingerprint
            else { throw CocoaError(.fileReadUnknown) }
            _ = try await workspaceAction(core, ["action": "restore", "fingerprint": open.fingerprint])
            guard let importedFixture = ProcessInfo.processInfo.environment["MNEMO_SMOKE_IMPORT"] else {
                throw CocoaError(.fileNoSuchFile)
            }
            let cli = URL(fileURLWithPath: importedFixture).deletingLastPathComponent()
                .appendingPathComponent("codex-synthetic.jsonl").path
            try await Self.background {
                let settings = try Self.decode(IntelligencePreferences.self, core.intelligenceSettings())
                guard settings.provider == "disabled", settings.daily_limit == 10 else { throw CocoaError(.fileReadUnknown) }
                let preview = try Self.decode(CLISettingsView.Preview.self,
                                              core.cliPreview(path: cli, kind: "codex_cli", projectMetadata: false))
                let id = try core.cliImport(path: cli, kind: "codex_cli", projectMetadata: false,
                                            fingerprint: preview.fingerprint)
                let page = try Self.decode(SearchPage.self, core.searchBySource(text: "", provider: nil,
                                            source: "codex_cli", from: nil, before: nil, offset: 0))
                guard preview.summary.messages == 2, page.results.first?.conversation_id == id
                else { throw CocoaError(.fileReadUnknown) }
            }
            try await Self.background {
                let quotes = try Self.decode([BoardQuote].self, core.askBoardExcerpts(board: target, question: "fixture"))
                guard !quotes.isEmpty, quotes.allSatisfy({ $0.conversation_id == chat })
                else { throw CocoaError(.fileReadUnknown) }
                do {
                    _ = try core.previewBoardAnalysis(board: target, question: "fixture", operation: "answer_question")
                    throw CocoaError(.fileReadUnknown)
                } catch CoreError.ProviderUnavailable {}
            }
            let suite = "com.localmemory.mnemo.smoke.\(UUID().uuidString)"
            guard let preferences = UserDefaults(suiteName: suite) else { throw CocoaError(.fileReadUnknown) }
            defer { preferences.removePersistentDomain(forName: suite) }
            let launcher = LauncherSettings(defaults: preferences)
            guard launcher.shortcut == .optionSpace, !launcher.loginEnabled else {
                throw CocoaError(.fileReadUnknown)
            }
            launcher.select(.disabled)
            guard LauncherSettings(defaults: preferences).shortcut == .disabled else {
                throw CocoaError(.fileReadUnknown)
            }
            print("App launch, capture settings, search, detail, import, diagnostics, deletion, boards, Rediscover and quit: passed")
            fflush(stdout)
            NSApplication.shared.terminate(nil)
        } catch {
            FileHandle.standardError.write(Data("App launch smoke failed.\n".utf8))
            exit(1)
        }
    }
}

// Every exported call retains the Rust object. The Rust worker serializes database access.
extension MnemoCore: @unchecked Sendable {}
extension BrowserServer: @unchecked Sendable {}
extension CliWatcher: @unchecked Sendable {}
