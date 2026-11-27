import SwiftUI

struct CardEvidence: Decodable {
    let conversation_id: String
    let span: SourceSpan
    let quote: String?
}

struct BoardCardsView: View {
    let core: MnemoCore
    let detail: BoardDetails
    let tasksOnly: Bool
    let reload: () async -> Void
    let openSource: (SearchHit) -> Void
    @StateObject private var state = Editor()

    @MainActor
    final class Editor: ObservableObject {
        @Published var showing = false
        @Published var item: WorkspaceCard?
        @Published var title = ""
        @Published var body = ""
        @Published var kind = "note"
        @Published var sources: [CardEvidence] = []
        @Published var error: String?
        @Published var dueEnabled = false
        @Published var due = Date()
    }

    private var editable: Bool { detail.board.archived_at == nil }
    private var items: [WorkspaceCard] { tasksOnly ? detail.tasks : detail.items }

    var body: some View {
        List {
            Section {
                if items.isEmpty { Text(tasksOnly ? "No tasks yet." : "No cards yet.").foregroundStyle(.secondary) }
                ForEach(items) { item in
                    VStack(alignment: .leading, spacing: 6) {
                        Button(item.title) { open(item) }.buttonStyle(.plain).font(.headline)
                        Text(verbatim: item.body)
                        Text([item.kind, item.task_state ?? item.review_state].map {
                            $0.replacingOccurrences(of: "_", with: " ").capitalized
                        }.joined(separator: " · "))
                        .font(.caption).foregroundStyle(.secondary)
                    }
                    .contextMenu {
                        if editable && !tasksOnly {
                            Button("Move Up") { Task { await move(item, by: -1) } }
                            Button("Move Down") { Task { await move(item, by: 1) } }
                        }
                    }
                }
            } header: {
                HStack {
                    Text(tasksOnly ? "Tasks" : "Knowledge")
                    Spacer()
                    if editable { Button(tasksOnly ? "New Task" : "New Card") { open(nil) } }
                }
            }
        }
        .sheet(isPresented: $state.showing) { editor }
        .alert("Card update failed", isPresented: Binding(get: { state.error != nil }, set: {
            if !$0 { state.error = nil }
        })) { Button("OK") { state.error = nil } } message: { Text(state.error ?? "") }
    }

    private var editor: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(state.item == nil ? "New Card" : "Knowledge Card").font(.title2.weight(.semibold))
            if state.item == nil {
                Picker("Kind", selection: $state.kind) {
                    ForEach(["idea", "plan", "decision", "task", "question", "note"], id: \.self) {
                        Text($0.capitalized).tag($0)
                    }
                }
            }
            TextField("Title", text: $state.title).disabled(!editable)
            TextEditor(text: $state.body).border(.quaternary).disabled(!editable).accessibilityLabel("Card text")
            if !state.sources.isEmpty {
                ForEach(Array(state.sources.enumerated()), id: \.offset) { _, source in
                    Button(source.quote ?? "Source changed") {
                        state.showing = false
                        openSource(localConversationHit(id: source.conversation_id, title: "Evidence",
                                                        message: source.span.message_id))
                    }
                }
            }
            if let item = state.item, editable {
                if item.origin == "extracted" {
                    HStack {
                        Button("Confirm") { Task { await apply(["action": "review", "item": item.id, "confirmed": true]) } }
                        Button("Reject") { Task { await apply(["action": "review", "item": item.id, "confirmed": false]) } }
                        Button("Convert to Independent Note") {
                            Task { await apply(["action": "convert_to_note", "item": item.id]) }
                        }
                    }
                }
                if let taskState = item.task_state {
                    HStack {
                        Toggle("Due date", isOn: $state.dueEnabled)
                        if state.dueEnabled { DatePicker("Due", selection: $state.due, displayedComponents: .date) }
                        Button("Save Due Date") { Task { await task(item, taskState) } }
                        Menu("Task Status") {
                            ForEach(["open", "in_progress", "done", "dismissed"], id: \.self) { status in
                                Button(status.replacingOccurrences(of: "_", with: " ").capitalized) {
                                    Task { await task(item, status) }
                                }
                            }
                        }
                    }
                }
            }
            HStack {
                Spacer()
                Button("Close") { state.showing = false }.keyboardShortcut(.cancelAction)
                if editable {
                    Button("Save") {
                        Task {
                            var action: [String: Any] = ["action": "add_item", "kind": state.kind,
                                                         "title": state.title, "body": state.body]
                            if let item = state.item {
                                action["action"] = "edit_item"; action["item"] = item.id
                                action.removeValue(forKey: "kind")
                            }
                            await apply(action)
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(state.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .padding(20).frame(width: 600, height: 450)
    }

    private func open(_ item: WorkspaceCard?) {
        state.item = item
        state.title = item?.title ?? ""
        state.body = item?.body ?? ""
        state.kind = item?.kind ?? (tasksOnly ? "task" : "note")
        state.dueEnabled = item?.due_at != nil
        state.due = item?.due_at.map(workspaceDate) ?? Date()
        state.sources = []
        state.showing = true
        guard let item else { return }
        let board = detail.board.id
        let core = self.core
        Task {
            let sources = try? await Workspace.background {
                try Workspace.decode([CardEvidence].self, core.knowledgeEvidence(board: board, item: item.id))
            }
            if state.item?.id == item.id { state.sources = sources ?? [] }
        }
    }

    private func task(_ item: WorkspaceCard, _ status: String) async {
        let due: Any = state.dueEnabled ? Int64(state.due.timeIntervalSince1970 * 1_000) as Any : NSNull()
        await apply(["action": "task", "item": item.id, "state": status, "due": due])
    }

    private func move(_ item: WorkspaceCard, by delta: Int) async {
        var ids = detail.items.map(\.id)
        guard let index = ids.firstIndex(of: item.id), ids.indices.contains(index + delta) else { return }
        ids.swapAt(index, index + delta)
        await apply(["action": "order_items", "items": ids])
    }

    private func apply(_ action: [String: Any]) async {
        var action = action
        action["board"] = detail.board.id
        do {
            _ = try await workspaceAction(core, action)
            state.showing = false
            await reload()
        } catch {
            state.showing = false
            state.error = "Mnemo couldn’t apply this change."
        }
    }
}
