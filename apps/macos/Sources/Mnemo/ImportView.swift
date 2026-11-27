import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct ImportPreview: Decodable {
    let fingerprint: String
    let conversations: Int
    let messages: Int
    let skipped: Int
}

struct ImportView: View {
    let core: MnemoCore
    let completed: () -> Void
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = ImportState()

    @MainActor
    final class ImportState: ObservableObject {
        @Published var provider = NativeProvider.chatgpt
        @Published var title = ""
        @Published var question = ""
        @Published var answer = ""
        @Published var file: URL?
        @Published var preview: ImportPreview?
        @Published var busy = false
        @Published var importing = false
        @Published var message: String?
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Import Conversations").font(.title2.weight(.semibold))
                Spacer()
                Button("Done") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                    .disabled(state.busy)
            }
            TabView {
                fileTab.tabItem { Text("JSON File") }
                pasteTab.tabItem { Text("Paste Text") }
            }
            if state.busy {
                ProgressView(state.importing ? "Importing conversations…" : "Working…")
            }
            if let message = state.message {
                Text(message).foregroundStyle(.secondary)
            }
        }
        .padding(20)
        .frame(width: 640, height: 520)
        .interactiveDismissDisabled(state.busy)
    }

    private var fileTab: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Choose a normalized JSON file or a ChatGPT conversations.json export.")
                .foregroundStyle(.secondary)
            Button("Choose JSON File…") { chooseFile() }.disabled(state.busy)
            if let file = state.file { Text(file.lastPathComponent).font(.headline) }
            if let preview = state.preview {
                LabeledContent("Conversations", value: String(preview.conversations))
                LabeledContent("Messages", value: String(preview.messages))
                LabeledContent("Unsupported entries skipped", value: String(preview.skipped))
                Button("Confirm Import") { Task { await commit(preview) } }
                    .disabled(state.busy || preview.conversations == 0)
            }
            if state.importing {
                Button("Cancel Import") {
                    let core = self.core
                    Task { try? await Workspace.background { try core.cancelImport() } }
                }
            }
            Spacer()
        }
        .padding(16)
    }

    private var pasteTab: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("Provider", selection: $state.provider) {
                ForEach(NativeProvider.allCases, id: \.self) { provider in
                    Text(provider.label).tag(provider)
                }
            }
            TextField("Conversation title", text: $state.title)
            Text("User message").font(.caption.weight(.semibold))
            TextEditor(text: $state.question).border(.quaternary).accessibilityLabel("User message")
            Text("Assistant message").font(.caption.weight(.semibold))
            TextEditor(text: $state.answer).border(.quaternary).accessibilityLabel("Assistant message")
            Button("Save Conversation") { Task { await paste() } }
                .disabled(state.busy || [state.question, state.answer].allSatisfy {
                    $0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                })
        }
        .padding(16)
    }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        panel.begin { response in
            guard response == .OK, let url = panel.url else { return }
            Task { await preview(url) }
        }
    }

    private func preview(_ file: URL) async {
        state.busy = true
        state.message = nil
        state.preview = nil
        state.file = file
        defer { state.busy = false }
        do {
            let core = self.core
            state.preview = try await Workspace.background {
                try Workspace.decode(ImportPreview.self, core.previewImport(path: file.path))
            }
        } catch {
            state.message = "Mnemo couldn’t read this export. Choose a supported JSON file under 100 MiB."
        }
    }

    private func commit(_ preview: ImportPreview) async {
        guard let file = state.file, !state.busy else { return }
        state.busy = true
        state.importing = true
        state.message = nil
        defer { state.busy = false; state.importing = false }
        do {
            let core = self.core
            let count = try await Workspace.background {
                try core.importConversations(path: file.path, fingerprint: preview.fingerprint)
            }
            state.message = "Processed \(count) conversations. Previous imports were deduplicated."
            completed()
        } catch CoreError.Cancelled {
            state.message = "Import cancelled."
        } catch {
            state.message = "Import failed. Select the file again if it changed after preview."
        }
    }

    private func paste() async {
        let provider = state.provider.rawValue
        let title = state.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let question = state.question
        let answer = state.answer
        let core = self.core
        state.busy = true
        state.message = nil
        defer { state.busy = false }
        do {
            _ = try await Workspace.background {
                try core.pasteConversation(provider: provider, title: title.isEmpty ? "Pasted conversation" : title,
                                           user: question, assistant: answer)
            }
            state.question = ""
            state.answer = ""
            state.title = ""
            state.message = "Conversation saved locally."
            completed()
        } catch {
            state.message = "Mnemo couldn’t save this conversation."
        }
    }
}
