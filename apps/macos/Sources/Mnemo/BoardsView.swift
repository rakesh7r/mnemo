import SwiftUI

struct BoardsView: View {
    let core: MnemoCore
    @ObservedObject var workspace: Workspace
    @StateObject private var state = BoardState()

    @MainActor
    final class BoardState: ObservableObject {
        @Published var library: BoardLibrary?
        @Published var showArchived = false
        @Published var failed = false
        @Published var creating = false
        @Published var title = ""
        @Published var summary = ""
        @Published var suggestion: SuggestedBoard?
    }

    var body: some View {
        Group {
            if let id = workspace.boardID {
                BoardDetailView(core: core, workspace: workspace, id: id).id(id)
            } else {
                libraryView
            }
        }
    }

    private var libraryView: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Project Boards").font(.largeTitle.weight(.semibold))
                Spacer()
                Toggle("Archived", isOn: $state.showArchived).toggleStyle(.checkbox)
                if !state.showArchived {
                    Button("Refresh Suggestions") {
                        Task {
                            do {
                                _ = try await workspaceAction(core, ["action": "suggestion_refresh"])
                                await reload()
                            } catch { workspace.error = "Mnemo couldn’t refresh board suggestions." }
                        }
                    }
                }
                Button("New Board", systemImage: "plus") {
                    state.title = ""
                    state.summary = ""
                    state.creating = true
                }
                .buttonStyle(.borderedProminent)
            }
            if state.failed {
                ContentUnavailableView("Boards unavailable", systemImage: "exclamationmark.folder")
            } else if let library = state.library {
                if library.boards.isEmpty && library.suggestions.isEmpty {
                    ContentUnavailableView(state.showArchived ? "No archived boards" : "No boards yet",
                                           systemImage: "rectangle.grid.1x2")
                } else {
                    List {
                        Section("Boards") {
                            ForEach(library.boards) { board in
                                Button { workspace.boardID = board.id } label: {
                                    VStack(alignment: .leading, spacing: 5) {
                                        Text(board.title).font(.headline)
                                        if !board.description.isEmpty {
                                            Text(board.description).foregroundStyle(.secondary).lineLimit(2)
                                        }
                                        Text(workspaceDate(board.updated_at), style: .date).font(.caption)
                                    }
                                    .padding(.vertical, 6)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        if !library.suggestions.isEmpty {
                            Section("Experimental Suggestions") {
                                ForEach(library.suggestions) { suggestion in
                                    Button(suggestion.title) { state.suggestion = suggestion }.buttonStyle(.plain)
                                }
                            }
                        }
                    }
                    .listStyle(.plain)
                }
            } else {
                ProgressView("Loading boards…")
            }
        }
        .padding(24)
        .navigationTitle("Boards")
        .task(id: state.showArchived) { await reload() }
        .sheet(item: $state.suggestion, onDismiss: { Task { await reload() } }) { suggestion in
            BoardSuggestionView(core: core, suggestion: suggestion, destinations: state.library?.boards ?? []) { id in
                workspace.boardID = id
            }
        }
        .sheet(isPresented: $state.creating) {
            VStack(alignment: .leading, spacing: 14) {
                Text("New Board").font(.title2.weight(.semibold))
                TextField("Name", text: $state.title)
                TextField("Description", text: $state.summary)
                HStack {
                    Spacer()
                    Button("Cancel") { state.creating = false }.keyboardShortcut(.cancelAction)
                    Button("Create") {
                        Task {
                            await create()
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(state.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
            .padding(22)
            .frame(width: 440)
        }
    }

    private func reload() async {
        let archived = state.showArchived
        let core = self.core
        do {
            let library = try await Workspace.background {
                try Workspace.decode(BoardLibrary.self, core.boardLibrary(archived: archived))
            }
            guard !Task.isCancelled, archived == state.showArchived else { return }
            state.library = library
            state.failed = false
        } catch {
            guard !Task.isCancelled else { return }
            state.failed = true
        }
    }

    private func create() async {
        do {
            let id = try await workspaceAction(core, [
                "action": "create", "title": state.title, "description": state.summary, "color": "blue",
            ])
            state.creating = false
            state.showArchived = false
            workspace.boardID = id
            await reload()
        } catch {
            workspace.error = "Mnemo couldn’t create this board."
        }
    }
}
