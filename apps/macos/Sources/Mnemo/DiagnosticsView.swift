import AppKit
import SwiftUI

struct Diagnostics: Decodable {
    let conversations: UInt64
    let messages: UInt64
    let chunks: UInt64
    let vectors: UInt64
    let keyword_jobs: UInt64
    let embedding_jobs: UInt64
    let failed_jobs: UInt64
    let model_loaded: Bool
}

struct DiagnosticsView: View {
    let core: MnemoCore
    let deleteAll: () async throws -> Void
    @StateObject private var state = DiagnosticsState()

    @MainActor
    final class DiagnosticsState: ObservableObject {
        @Published var diagnostics: Diagnostics?
        @Published var busy = false
        @Published var message: String?
        @Published var confirmDelete = false
    }

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                if let counts = state.diagnostics {
                    LabeledContent("Search mode", value: counts.model_loaded ? "Local embeddings" : "Keyword only")
                    LabeledContent("Conversations", value: String(counts.conversations))
                    LabeledContent("Messages", value: String(counts.messages))
                    LabeledContent("Keyword chunks", value: String(counts.chunks))
                    LabeledContent("Stored embeddings", value: String(counts.vectors))
                    LabeledContent("Indexing queued", value: String(counts.keyword_jobs))
                    LabeledContent("Waiting for embeddings", value: String(counts.embedding_jobs))
                    LabeledContent("Failed indexing jobs", value: String(counts.failed_jobs))
                }
                HStack {
                    Button("Refresh Counts") { Task { await refresh() } }
                    Button("Load Local Model…") { pickModel() }
                }
                .disabled(state.busy)
                HStack {
                    Button("Rebuild Index") { Task { await maintain(.reindex) } }
                    Button("Compact Storage") { Task { await maintain(.compact) } }
                    Button("Delete All Data…", role: .destructive) { state.confirmDelete = true }
                }
                .disabled(state.busy)
                if state.busy { ProgressView() }
                if let message = state.message { Text(message).foregroundStyle(.secondary) }
                Text("BGE-small-en-v1.5 · MIT · 133.8 MB. Install the pinned model and tokenizer with scripts/setup-model.sh, then choose the asset folder and a trusted ONNX Runtime library.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(7)
        } label: {
            Text("Local Search Index").font(.headline)
        }
        .confirmationDialog("Delete all local conversations and indexes?", isPresented: $state.confirmDelete) {
            Button("Delete All Data", role: .destructive) { Task { await maintain(.delete) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Capture will pause and local conversation data will be removed. Model files are kept.")
        }
        .task { await refresh() }
    }

    private enum Maintenance {
        case reindex, compact, delete
    }

    private func maintain(_ operation: Maintenance) async {
        state.busy = true
        state.message = nil
        defer { state.busy = false }
        let core = self.core
        do {
            switch operation {
            case .reindex:
                try await Workspace.background { try core.reindex() }
                state.message = "Rebuild queued."
            case .compact:
                try await Workspace.background { try core.compact() }
                state.message = "Local storage compacted."
            case .delete:
                try await deleteAll()
                state.message = "Local data deleted."
            }
            await refresh()
        } catch {
            state.message = "The storage operation couldn’t be completed."
        }
    }

    private func refresh() async {
        let core = self.core
        do {
            state.diagnostics = try await Workspace.background {
                try Workspace.decode(Diagnostics.self, core.diagnostics())
            }
        } catch {
            state.message = "Index counts are unavailable."
        }
    }

    private func pickModel() {
        let folder = NSOpenPanel()
        folder.canChooseFiles = false
        folder.canChooseDirectories = true
        folder.message = "Choose the folder containing the pinned model.onnx and tokenizer.json."
        folder.begin { response in
            guard response == .OK, let assets = folder.url else { return }
            let runtime = NSOpenPanel()
            runtime.message = "Choose an installed, trusted ONNX Runtime .dylib. Mnemo loads this library locally."
            runtime.begin { response in
                guard response == .OK, let library = runtime.url, library.pathExtension == "dylib" else { return }
                Task { await load(assets: assets, runtime: library) }
            }
        }
    }

    private func load(assets: URL, runtime: URL) async {
        state.busy = true
        state.message = nil
        defer { state.busy = false }
        let core = self.core
        do {
            try await Workspace.background {
                try core.configureLocalEmbedding(assets: assets.path, runtime: runtime.path)
            }
            await refresh()
        } catch {
            state.message = "Mnemo couldn’t verify or load the selected model and runtime."
        }
    }
}
