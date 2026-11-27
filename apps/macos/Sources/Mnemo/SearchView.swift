import SwiftUI

struct SearchHit: Decodable, Identifiable, Hashable {
    let conversation_id: String
    let message_id: String
    let provider: String
    let source_kind: String
    let title: String
    let date: Int64
    let snippet: String

    var id: String { message_id }
    var providerLabel: String {
        if source_kind == "codex_cli" { return "Codex CLI" }
        if source_kind == "claude_code_cli" { return "Claude Code" }
        return NativeProvider(rawValue: provider)?.label ?? "Unknown"
    }
    var timestamp: Date { Date(timeIntervalSince1970: Double(date) / 1_000) }
}

struct SearchPage: Decodable {
    let mode: String
    let results: [SearchHit]
}

struct SearchView: View {
    enum DateRange: String, CaseIterable {
        case all = "Any time"
        case week = "Past 7 days"
        case month = "Past 30 days"

        var from: Int64? {
            let days: Int
            switch self {
            case .all: return nil
            case .week: days = 7
            case .month: days = 30
            }
            return Calendar.current.date(byAdding: .day, value: -days, to: Date())
                .map { Int64($0.timeIntervalSince1970 * 1_000) }
        }
    }

    struct Query: Hashable {
        var text = ""
        var provider = ""
        var source = ""
        var date = DateRange.all
    }

    let core: MnemoCore
    let dataRevision: Int
    let openImport: () -> Void
    @StateObject private var state = StateModel()

    @MainActor
    final class StateModel: ObservableObject {
        @Published var query = Query()
        @Published var hits: [SearchHit] = []
        @Published var selected: String?
        @Published var opened: SearchHit?
        @Published var mode = "keyword_only"
        @Published var loading = false
        @Published var searchError = false
        @Published var more = false
        var request = UUID()
    }

    @FocusState private var inputFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 9) {
                Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
                TextField("Search conversations", text: $state.query.text)
                    .textFieldStyle(.plain)
                    .focused($inputFocused)
                    .onSubmit { state.selected = state.hits.first?.id; inputFocused = false }
            }
            .padding(11)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 9))
            HStack {
                Picker("Provider", selection: $state.query.provider) {
                    Text("All providers").tag("")
                    ForEach(NativeProvider.allCases, id: \.self) { provider in
                        Text(provider.label).tag(provider.rawValue)
                    }
                    Text("Unknown").tag("unknown")
                }
                Picker("Source", selection: $state.query.source) {
                    Text("All sources").tag("")
                    Text("Codex CLI").tag("codex_cli")
                    Text("Claude Code").tag("claude_code_cli")
                }
                Picker("Date", selection: $state.query.date) {
                    ForEach(DateRange.allCases, id: \.self) { range in Text(range.rawValue).tag(range) }
                }
                Spacer()
                Text(state.mode == "hybrid" ? "Hybrid search" : "Keyword search")
                    .font(.caption).foregroundStyle(.secondary)
            }
            if state.loading && state.hits.isEmpty {
                ProgressView("Searching…").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if state.searchError {
                ContentUnavailableView("Search unavailable", systemImage: "exclamationmark.magnifyingglass")
            } else if state.hits.isEmpty {
                ContentUnavailableView {
                    Label(state.query.text.isEmpty ? "No conversations yet" : "No matches",
                          systemImage: "magnifyingglass")
                } actions: {
                    Button("Import Conversations…", action: openImport)
                }
            } else {
                List(selection: $state.selected) {
                    ForEach(state.hits) { hit in
                        VStack(alignment: .leading, spacing: 5) {
                            HStack {
                                Text(hit.title).font(.headline)
                                Spacer()
                                Text(hit.timestamp, style: .date).font(.caption)
                            }
                            Text(hit.snippet).lineLimit(2)
                            Text(hit.providerLabel).font(.caption).foregroundStyle(.secondary)
                        }
                        .padding(.vertical, 6)
                        .tag(hit.id)
                        .onTapGesture(count: 2) { state.opened = hit }
                    }
                }
                .listStyle(.plain)
                HStack {
                    Button("Open Conversation") {
                        state.opened = state.hits.first { $0.id == state.selected }
                    }
                    .disabled(state.selected == nil)
                    if state.more {
                        Button("Show More") {
                            let snapshot = state.query
                            Task { await load(snapshot, append: true) }
                        }
                        .disabled(state.loading)
                    }
                }
            }
        }
        .padding(24)
        .navigationTitle("Search")
        .task(id: state.query) {
            let snapshot = state.query
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            await load(snapshot, append: false)
        }
        .onChange(of: dataRevision) {
            let query = state.query
            Task { await load(query, append: false) }
        }
        .onAppear { inputFocused = true }
        .sheet(item: $state.opened) { hit in
            ConversationView(core: core, hit: hit) {
                state.hits.removeAll { $0.conversation_id == hit.conversation_id }
                let query = state.query
                Task { await load(query, append: false) }
            }
        }
    }

    private func load(_ snapshot: Query, append: Bool) async {
        let offset = append ? state.hits.count : 0
        let core = self.core
        let request = UUID()
        state.request = request
        state.loading = true
        if !append {
            state.hits = []
            state.searchError = false
        }
        defer { if state.request == request { state.loading = false } }
        do {
            let page = try await Workspace.background {
                try Workspace.decode(SearchPage.self, core.searchBySource(
                    text: snapshot.text, provider: snapshot.provider.isEmpty ? nil : snapshot.provider,
                    source: snapshot.source.isEmpty ? nil : snapshot.source,
                    from: snapshot.date.from, before: nil, offset: UInt32(offset)
                ))
            }
            guard !Task.isCancelled, snapshot == state.query, state.request == request else { return }
            state.mode = page.mode
            if append { state.hits += page.results } else { state.hits = page.results; state.selected = nil }
            state.more = page.results.count == 20
            state.searchError = false
        } catch {
            guard !Task.isCancelled, snapshot == state.query, state.request == request else { return }
            state.searchError = true
        }
    }
}
