import SwiftUI

struct BoardQuote: Decodable, Identifiable {
    let provider: String
    let conversation_id: String
    let span: SourceSpan
    let quote: String
    let excluded: Bool
    var id: String { span.message_id }
}

struct AnalysisPreview: Decodable {
    let fingerprint: String
    let exact_json: String
    let source_providers: [String]
    let excluded_sources: Int
    let redacted_sources: Int
    let redacted_question: Bool
}

struct AnalysisResult: Decodable {
    let answer: String?
    let evidence: [SourceSpan]?
    let count: Int?
}

struct AskBoardView: View {
    let core: MnemoCore
    let board: ProjectBoard
    let didApply: () async -> Void
    let openSource: (SearchHit) -> Void
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = AnalysisState()

    @MainActor
    final class AnalysisState: ObservableObject {
        @Published var settings = IntelligencePreferences()
        @Published var question = ""
        @Published var operation = "answer_question"
        @Published var sources: [BoardQuote]?
        @Published var preview: AnalysisPreview?
        @Published var result: AnalysisResult?
        @Published var busy = false
        @Published var generating = false
        @Published var message: String?
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Ask \(board.title)").font(.title2.weight(.semibold))
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction).disabled(state.generating)
            }
            if state.settings.provider == "ollama", board.archived_at == nil {
                Picker("Operation", selection: $state.operation) {
                    Text("Ask a question").tag("answer_question")
                    Text("Suggest knowledge cards").tag("extract_items")
                    Text("Summarize the board").tag("summarize_board")
                }
                .disabled(state.busy || state.preview != nil)
                Text("Local Ollama · \(state.settings.model)").font(.caption).foregroundStyle(.secondary)
            } else {
                Text("Search this board for source excerpts.").foregroundStyle(.secondary)
            }
            if state.operation == "answer_question" {
                TextField("Question", text: $state.question).disabled(state.busy || state.preview != nil)
                    .onSubmit { Task { await prepare() } }
            }
            if let preview = state.preview {
                previewView(preview)
            } else {
                HStack {
                    Button("Find Excerpts") { Task { await find() } }
                    if state.settings.provider == "ollama", board.archived_at == nil {
                        Button("Preview Payload") { Task { await prepare() } }.buttonStyle(.borderedProminent)
                    }
                    if state.generating {
                        Button("Cancel Generation") {
                            let core = self.core
                            Task { try? await Workspace.background { try core.cancelBoardAnalysis() } }
                        }
                    }
                }
                .disabled(state.busy && !state.generating)
                if let result = state.result { answerView(result) }
                if let sources = state.sources {
                    List {
                        Section("Local Source Excerpts") {
                            if sources.isEmpty { Text("No relevant excerpts in this board.").foregroundStyle(.secondary) }
                            ForEach(sources) { source in
                                VStack(alignment: .leading, spacing: 5) {
                                    Text(verbatim: source.quote).textSelection(.enabled)
                                    Button(source.excluded ? "Open Excluded Source" : "Open Source") {
                                        open(source)
                                    }.buttonStyle(.borderless)
                                }
                            }
                        }
                    }
                } else {
                    Spacer()
                }
            }
            if state.busy { ProgressView(state.generating ? "Generating locally…" : "Retrieving excerpts…") }
            if let message = state.message { Text(message).font(.caption).foregroundStyle(.secondary) }
        }
        .padding(22)
        .frame(width: 680, height: 570)
        .interactiveDismissDisabled(state.generating)
        .task {
            let core = self.core
            let value = try? await Workspace.background {
                try Workspace.decode(IntelligencePreferences.self, core.intelligenceSettings())
            }
            if let value { state.settings = value }
        }
        .onDisappear {
            let core = self.core
            Task { try? await Workspace.background { try core.discardBoardAnalysis() } }
        }
    }

    private func previewView(_ preview: AnalysisPreview) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Review what Mnemo will send to local Ollama.").font(.headline)
            Text("Sources: \(preview.source_providers.joined(separator: ", "))")
            if preview.excluded_sources > 0 || preview.redacted_sources > 0 || preview.redacted_question {
                Text("Excluded \(preview.excluded_sources) private sources and \(preview.redacted_sources) sensitive excerpts. Review the remaining text for secrets.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            ScrollView {
                Text(verbatim: preview.exact_json).font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
            HStack {
                Button("Discard") {
                    state.preview = nil
                    let core = self.core
                    Task { try? await Workspace.background { try core.discardBoardAnalysis() } }
                }
                Spacer()
                Button("Approve Local Request") { Task { await approve(preview) } }.buttonStyle(.borderedProminent)
            }
        }
    }

    @ViewBuilder private func answerView(_ result: AnalysisResult) -> some View {
        if let answer = result.answer {
            VStack(alignment: .leading, spacing: 6) {
                Text("Generated Answer").font(.headline)
                Text(verbatim: answer.isEmpty ? "The selected sources did not support an answer." : answer)
                    .textSelection(.enabled)
                ForEach(Array((result.evidence ?? []).enumerated()), id: \.offset) { _, span in
                    if let match = state.sources?.first(where: { $0.span.message_id == span.message_id }) {
                        Button("Open evidence") { open(match) }.buttonStyle(.link)
                    }
                }
            }
        }
    }

    private func open(_ source: BoardQuote) {
        dismiss()
        openSource(localConversationHit(id: source.conversation_id, title: "Board source", message: source.span.message_id))
    }

    private func retrieve() async throws -> [BoardQuote] {
        let core = self.core
        let board = self.board.id
        let question = state.operation == "answer_question" ? state.question : ""
        return try await Workspace.background {
            try Workspace.decode([BoardQuote].self, core.askBoardExcerpts(board: board, question: question))
        }
    }

    private func find() async {
        guard !state.busy else { return }
        state.busy = true
        defer { state.busy = false }
        state.message = nil
        state.result = nil
        do { state.sources = try await retrieve() }
        catch { state.message = "Mnemo couldn’t retrieve board excerpts." }
    }

    private func prepare() async {
        guard !state.busy else { return }
        if state.settings.provider != "ollama" { await find(); return }
        state.busy = true
        defer { state.busy = false }
        state.message = nil
        do {
            state.sources = try await retrieve()
            let core = self.core
            let board = self.board.id
            let question = state.question
            let operation = state.operation
            state.preview = try await Workspace.background {
                try Workspace.decode(AnalysisPreview.self, core.previewBoardAnalysis(board: board, question: question, operation: operation))
            }
        } catch { state.message = "A preview needs eligible excerpts, an enabled local model, and capture unpaused." }
    }

    private func approve(_ preview: AnalysisPreview) async {
        guard !state.busy else { return }
        let core = self.core
        state.preview = nil
        state.busy = true
        state.generating = true
        defer { state.busy = false; state.generating = false }
        do {
            let result = try await Workspace.background {
                try Workspace.decode(AnalysisResult.self, core.approveBoardAnalysis(fingerprint: preview.fingerprint))
            }
            state.result = result
            if let count = result.count {
                state.message = "Generated \(count) source-backed entries. Review them on the board."
                await didApply()
            }
        } catch CoreError.Cancelled { state.message = "Generation cancelled." }
        catch { state.message = "Generation failed. Check the local runtime and review the job status in Settings." }
    }
}
