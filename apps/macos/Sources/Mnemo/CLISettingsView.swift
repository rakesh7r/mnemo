import AppKit
import SwiftUI

struct CLISettingsView: View {
    struct Preview: Decodable {
        struct Summary: Decodable {
            let title: String
            let messages: Int
            let partial: Bool
        }
        let fingerprint: String
        let summary: Summary
    }

    let core: MnemoCore
    @ObservedObject var workspace: Workspace
    @StateObject private var state = Configuration()

    @MainActor
    final class Configuration: ObservableObject {
        @Published var kind = "codex_cli"
        @Published var projectMetadata = false
        @Published var file: URL?
        @Published var preview: Preview?
        @Published var status: String?
        var selectedKind = ""
        var selectedMetadata = false
    }

    var body: some View {
        GroupBox("CLI Transcripts") {
            VStack(alignment: .leading, spacing: 10) {
                Picker("Source", selection: $state.kind) {
                    Text("Codex CLI").tag("codex_cli")
                    Text("Claude Code").tag("claude_code_cli")
                }
                Toggle("Include the project folder name", isOn: $state.projectMetadata)
                HStack {
                    Button("Choose Transcript…") { pick(watch: false) }
                    if workspace.cliWatcher != nil {
                        Button("Stop Watching") {
                            workspace.cliWatcher?.stop()
                            workspace.cliWatcher = nil
                            state.status = "Watching stopped."
                        }
                    } else {
                        Button("Watch Folder…") { pick(watch: true) }.disabled(workspace.consent.paused)
                    }
                }
                if let watch = workspace.cliWatcher {
                    TimelineView(.periodic(from: .now, by: 2)) { _ in
                        LabeledContent(watch.isRunning() ? "Transcript watch" : "Watch stopped",
                                       value: "\(watch.importedFiles()) file updates")
                    }
                }
                if let preview = state.preview {
                    Text("\(preview.summary.title) · \(preview.summary.messages) messages")
                    if preview.summary.partial { Text("Incomplete lines are excluded.").font(.caption) }
                    Button("Confirm Import") { Task { await save(preview) } }
                }
                if let status = state.status { Text(status).font(.caption).foregroundStyle(.secondary) }
                Text("Select a JSONL file or the CLI’s sessions or projects folder. Watching ends when capture pauses or Mnemo quits.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(7)
        }
    }

    private func pick(watch: Bool) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = watch
        panel.canChooseFiles = !watch
        panel.allowsMultipleSelection = false
        panel.begin { response in
            guard response == .OK, let file = panel.url else { return }
            Task { await select(file, watch: watch) }
        }
    }

    private func select(_ file: URL, watch: Bool) async {
        let metadata = state.projectMetadata
        let kind = state.kind
        let core = self.core
        state.preview = nil
        state.status = nil
        do {
            if watch {
                let watcher = try await Workspace.background {
                    try core.startCliWatcher(path: file.path, kind: kind, projectMetadata: metadata)
                }
                workspace.cliWatcher = watcher
                state.status = "Watching the selected folder."
            } else {
                state.preview = try await Workspace.background {
                    try Workspace.decode(Preview.self, core.cliPreview(path: file.path, kind: kind, projectMetadata: metadata))
                }
                state.file = file
                state.selectedKind = kind
                state.selectedMetadata = metadata
            }
        } catch { state.status = "Mnemo couldn’t read the selected transcript or folder." }
    }

    private func save(_ preview: Preview) async {
        guard let file = state.file else { return }
        let core = self.core
        let kind = state.selectedKind
        let metadata = state.selectedMetadata
        do {
            _ = try await Workspace.background {
                try core.cliImport(path: file.path, kind: kind, projectMetadata: metadata, fingerprint: preview.fingerprint)
            }
            state.preview = nil
            state.status = "Transcript imported locally."
            workspace.searchRevision += 1
        } catch { state.status = "The transcript changed or is unavailable. Select it again to refresh the preview." }
    }
}
