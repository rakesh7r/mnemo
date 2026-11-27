import SwiftUI

struct AddBoardConversationView: View {
    let core: MnemoCore
    let board: String
    let members: Set<String>
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = SearchState()

    @MainActor
    final class SearchState: ObservableObject {
        @Published var text = ""
        @Published var hits: [SearchHit] = []
        @Published var failed = false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text("Add Conversation").font(.title2.weight(.semibold))
                Spacer()
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            TextField("Find a local conversation", text: $state.text)
            if state.failed { Text("Couldn’t load conversations.").foregroundStyle(.secondary) }
            List(state.hits) { hit in
                Button {
                    Task { await add(hit) }
                } label: {
                    VStack(alignment: .leading) {
                        Text(hit.title).font(.headline)
                        Text(hit.snippet).lineLimit(1).foregroundStyle(.secondary)
                    }
                }
                .buttonStyle(.plain)
            }
        }
        .padding(20)
        .frame(width: 620, height: 430)
        .task(id: state.text) {
            let text = state.text
            let core = self.core
            do {
                let page = try await Workspace.background {
                    try Workspace.decode(SearchPage.self, core.search(text: text, provider: nil, from: nil, before: nil, offset: 0))
                }
                guard !Task.isCancelled else { return }
                var added = members
                state.hits = page.results.filter { added.insert($0.conversation_id).inserted }
                state.failed = false
            } catch {
                if !Task.isCancelled { state.failed = true }
            }
        }
    }

    private func add(_ hit: SearchHit) async {
        do {
            _ = try await workspaceAction(core, ["action": "membership", "board": board,
                                                 "conversation": hit.conversation_id, "included": true])
            dismiss()
        } catch {
            state.failed = true
        }
    }
}
