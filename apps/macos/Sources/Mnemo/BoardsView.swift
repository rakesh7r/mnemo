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
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Project Boards").font(.largeTitle.weight(.semibold))
                Spacer()
                Toggle("Archived", isOn: $state.showArchived).toggleStyle(.checkbox)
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
                if library.boards.isEmpty {
                    ContentUnavailableView(state.showArchived ? "No archived boards" : "No boards yet",
                                           systemImage: "rectangle.grid.1x2")
                } else {
                    List(library.boards, selection: $workspace.boardID) { board in
                        VStack(alignment: .leading, spacing: 5) {
                            Text(board.title).font(.headline)
                            if !board.description.isEmpty {
                                Text(board.description).font(.callout).foregroundStyle(.secondary).lineLimit(2)
                            }
                            Text(workspaceDate(board.updated_at), style: .date).font(.caption)
                        }
                        .padding(.vertical, 6)
                        .tag(board.id)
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
