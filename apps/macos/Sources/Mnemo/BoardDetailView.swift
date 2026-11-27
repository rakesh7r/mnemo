import SwiftUI

struct BoardDetailView: View {
    enum Tab: String, CaseIterable {
        case overview = "Overview"
        case conversations = "Conversations"
        case knowledge = "Knowledge"
        case tasks = "Tasks"
        case timeline = "Timeline"
    }

    let core: MnemoCore
    @ObservedObject var workspace: Workspace
    let id: String
    @StateObject private var state = DetailState()

    @MainActor
    final class DetailState: ObservableObject {
        @Published var detail: BoardDetails?
        @Published var destinations: [ProjectBoard] = []
        @Published var tab = Tab.overview
        @Published var failed = false
        @Published var editing = false
        @Published var analysis = false
        @Published var title = ""
        @Published var summary = ""
        @Published var showAdd = false
        @Published var confirmDelete = false
        @Published var merge: ProjectBoard?
        @Published var showingMerge = false
        @Published var opened: SearchHit?
        @Published var query = ""
        @Published var matches: BoardMatches?
        @Published var timelineFilter = ""
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Button("All Boards", systemImage: "chevron.left") { workspace.boardID = nil }
                .buttonStyle(.borderless)
            if let detail = state.detail {
                header(detail)
                Picker("Board section", selection: $state.tab) {
                    ForEach(Tab.allCases, id: \.self) { tab in Text(tab.rawValue).tag(tab) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                TextField("Search this board", text: $state.query)
                    .textFieldStyle(.roundedBorder)
                if !state.query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    searchResults
                } else {
                    sections(detail)
                }
            } else if state.failed {
                ContentUnavailableView("Board unavailable", systemImage: "exclamationmark.folder")
            } else {
                ProgressView("Loading board…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .padding(24)
        .navigationTitle(state.detail?.board.title ?? "Boards")
        .task { await reload() }
        .task(id: state.query) { await search() }
        .sheet(item: $state.opened, onDismiss: { Task { await reload() } }) { hit in
            ConversationView(core: core, hit: hit) { Task { await reload() } }
        }
        .sheet(isPresented: $state.showAdd, onDismiss: { Task { await reload() } }) {
            AddBoardConversationView(core: core, board: id, members: Set(state.detail?.conversations.map(\.id) ?? []))
        }
        .sheet(isPresented: $state.editing) { editSheet }
        .sheet(isPresented: $state.analysis) {
            if let board = state.detail?.board {
                AskBoardView(core: core, board: board, didApply: reload, openSource: { state.opened = $0 })
            }
        }
        .confirmationDialog("Delete this board?", isPresented: $state.confirmDelete) {
            Button("Delete Board", role: .destructive) {
                Task {
                    if await change(["action": "delete", "id": id, "confirmed": true], reload: false) {
                        workspace.boardID = nil
                    }
                }
            }
        } message: {
            Text("Original conversations remain in Mnemo.")
        }
        .confirmationDialog("Merge boards?", isPresented: $state.showingMerge, presenting: state.merge) { target in
            Button("Merge into \(target.title)") {
                Task {
                    if await change(["action": "merge", "source": id, "target": target.id, "confirmed": true], reload: false) {
                        workspace.boardID = target.id
                    }
                }
            }
        } message: { target in
            Text("Conversations, pins and cards will be combined in \(target.title). This board will be archived.")
        }
    }

    private func header(_ detail: BoardDetails) -> some View {
        HStack(alignment: .top) {
            VStack(alignment: .leading, spacing: 5) {
                Text(detail.board.title).font(.largeTitle.weight(.semibold))
                if !detail.board.description.isEmpty {
                    Text(detail.board.description).foregroundStyle(.secondary)
                }
                if detail.board.archived_at != nil { Text("Archived").font(.caption).foregroundStyle(.secondary) }
            }
            Spacer()
            Button("Ask Board") { state.analysis = true }
            Menu("Board Actions") {
                Button("Edit Board…") {
                    state.title = detail.board.title
                    state.summary = detail.board.description
                    state.editing = true
                }
                Button(detail.board.archived_at == nil ? "Archive Board" : "Restore Board") {
                    Task { _ = await change(["action": "archive", "id": id, "archived": detail.board.archived_at == nil]) }
                }
                if detail.board.archived_at == nil && !state.destinations.isEmpty {
                    Menu("Merge Into…") {
                        ForEach(state.destinations) { target in
                            Button(target.title) { state.merge = target; state.showingMerge = true }
                        }
                    }
                }
                Button("Delete Board…", role: .destructive) { state.confirmDelete = true }
            }
        }
    }

    @ViewBuilder
    private func sections(_ detail: BoardDetails) -> some View {
        switch state.tab {
        case .overview:
            List {
                Section("Board Activity") {
                    LabeledContent("Conversations", value: String(detail.overview.conversation_count))
                    LabeledContent("Pinned excerpts", value: String(detail.overview.pin_count))
                    LabeledContent("Confirmed cards", value: String(detail.overview.confirmed_count))
                    LabeledContent("Open tasks", value: String(detail.overview.open_tasks))
                }
                Section("Summary") {
                    if let summary = detail.overview.summary {
                        ForEach(Array(summary.enumerated()), id: \.offset) { _, line in Text(verbatim: line.text) }
                    } else if detail.overview.recent_titles.isEmpty {
                        Text("Add conversations to see their activity here.").foregroundStyle(.secondary)
                    } else {
                        ForEach(Array(detail.overview.recent_titles.enumerated()), id: \.offset) { _, title in
                            Text(verbatim: title)
                        }
                    }
                }
            }
        case .conversations:
            List {
                Section {
                    if detail.conversations.isEmpty { Text("No conversations added.").foregroundStyle(.secondary) }
                    ForEach(detail.conversations) { chat in
                        HStack {
                            Button(chat.title) { state.opened = chat.hit }.buttonStyle(.plain)
                            Spacer()
                            if detail.board.archived_at == nil {
                                Button("Remove") {
                                    Task { _ = await change(["action": "membership", "board": id,
                                                             "conversation": chat.id, "included": false]) }
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                    }
                } header: {
                    HStack {
                        Text("Conversations")
                        Spacer()
                        Button("Add Conversation…") { state.showAdd = true }
                            .disabled(detail.board.archived_at != nil)
                    }
                }
                Section("Pinned Excerpts") {
                    if detail.pins.isEmpty { Text("No pinned excerpts.").foregroundStyle(.secondary) }
                    ForEach(detail.pins) { pin in
                        HStack {
                            Button(pin.text ?? "Source edited · pin is stale") {
                                open(pin)
                            }
                            .buttonStyle(.plain)
                            Spacer()
                            if detail.board.archived_at == nil {
                                Button("Unpin") {
                                    Task { _ = await change(["action": "unpin", "board": id, "pin": pin.id]) }
                                }
                                .buttonStyle(.borderless)
                            }
                        }
                    }
                }
            }
        case .knowledge, .tasks:
            BoardCardsView(core: core, detail: detail, tasksOnly: state.tab == .tasks,
                           reload: reload, openSource: { state.opened = $0 })
        case .timeline:
            VStack(alignment: .leading) {
                Picker("Event", selection: $state.timelineFilter) {
                    Text("All events").tag("")
                    Text("Conversations").tag("conversation")
                    Text("Membership").tag("membership")
                    Text("Knowledge").tag("knowledge")
                }
                List(detail.timeline.filter { state.timelineFilter.isEmpty || $0.kind == state.timelineFilter }) { event in
                    VStack(alignment: .leading, spacing: 4) {
                        if let chat = event.conversation_id {
                            Button(event.title) { state.opened = localConversationHit(id: chat, title: event.title) }
                                .buttonStyle(.plain)
                        } else {
                            Text(event.title)
                        }
                        HStack {
                            Text(event.label)
                            Text(workspaceDate(event.timestamp), style: .date)
                        }
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private var searchResults: some View {
        if let matches = state.matches {
            List {
                Section("Conversations") {
                    ForEach(matches.conversations) { hit in
                        Button(hit.title) { state.opened = hit }.buttonStyle(.plain)
                    }
                }
                Section("Knowledge") {
                    ForEach(matches.notes.map(\.item)) { item in
                        VStack(alignment: .leading) { Text(item.title).font(.headline); Text(item.body) }
                    }
                }
                Section("Pinned Excerpts") {
                    ForEach(matches.excerpts) { pin in
                        Button(pin.text ?? "Pinned excerpt") { open(pin) }.buttonStyle(.plain)
                    }
                }
            }
        } else {
            ProgressView("Searching board…").frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var editSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Edit Board").font(.title2.weight(.semibold))
            TextField("Name", text: $state.title)
            TextField("Description", text: $state.summary)
            HStack {
                Spacer()
                Button("Cancel") { state.editing = false }.keyboardShortcut(.cancelAction)
                Button("Save") {
                    Task {
                        if await change(["action": "edit", "id": id, "title": state.title,
                                         "description": state.summary, "color": state.detail?.board.color ?? "blue"]) {
                            state.editing = false
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(state.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(22)
        .frame(width: 440)
    }

    private func open(_ pin: BoardExcerpt) {
        state.opened = localConversationHit(id: pin.conversation_id, title: "Pinned conversation", message: pin.span.message_id)
    }

    private func reload() async {
        let core = self.core
        let id = self.id
        do {
            let detail = try await Workspace.background { try Workspace.decode(BoardDetails.self, core.boardDetail(id: id)) }
            guard !Task.isCancelled else { return }
            state.detail = detail
            state.failed = false
            let library = try await Workspace.background { try Workspace.decode(BoardLibrary.self, core.boardLibrary(archived: false)) }
            state.destinations = library.boards.filter { $0.id != id }
        } catch {
            if !Task.isCancelled && state.detail == nil { state.failed = true }
        }
    }

    private func search() async {
        let text = state.query.trimmingCharacters(in: .whitespacesAndNewlines)
        state.matches = nil
        guard !text.isEmpty else { return }
        let id = self.id
        let core = self.core
        try? await Task.sleep(for: .milliseconds(180))
        guard !Task.isCancelled else { return }
        do {
            let data = try await Workspace.background { try Workspace.decode(BoardMatches.self, core.boardSearch(id: id, text: text)) }
            if !Task.isCancelled { state.matches = data }
        } catch {
            if !Task.isCancelled { workspace.error = "Board search is unavailable." }
        }
    }

    @discardableResult
    private func change(_ action: [String: Any], reload refresh: Bool = true) async -> Bool {
        do {
            _ = try await workspaceAction(core, action)
            if refresh { await reload() }
            return true
        } catch {
            workspace.error = "Mnemo couldn’t update this board."
            return false
        }
    }
}
