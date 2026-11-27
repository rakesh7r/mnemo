import SwiftUI

struct RediscoverView: View {
    let core: MnemoCore
    @ObservedObject var workspace: Workspace
    @StateObject private var state = RediscoverState()

    @MainActor
    final class RediscoverState: ObservableObject {
        @Published var model: RediscoveryResponse?
        @Published var failed = false
    }

    var body: some View {
        Group {
            if let model = state.model {
                List {
                    section("Dormant Ideas and Plans", items: model.items.dormant, empty: "No dormant ideas or plans.")
                    section("Open Tasks", items: model.items.tasks, empty: "No confirmed open tasks.")
                    section("Related Conversations", items: model.items.related, empty: "No related conversations yet.")
                }
                .listStyle(.inset)
            } else if state.failed {
                ContentUnavailableView("Rediscover unavailable", systemImage: "exclamationmark.clock")
            } else {
                ProgressView("Loading Rediscover…")
            }
        }
        .navigationTitle("Rediscover")
        .task { await reload() }
    }

    private func section(_ title: String, items: [LocalRediscoveryItem], empty: String) -> some View {
        Section(title) {
            if items.isEmpty {
                Text(empty).foregroundStyle(.secondary)
            }
            ForEach(items) { item in
                HStack {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.title).font(.headline)
                        Text(item.reason).font(.caption).foregroundStyle(.secondary)
                        Text(workspaceDate(item.activity), style: .date).font(.caption)
                    }
                    Spacer()
                    Button(item.board_title) {
                        workspace.boardID = item.board_id
                        workspace.destination = .boards
                    }
                }
                .padding(.vertical, 5)
            }
        }
    }

    private func reload() async {
        let core = self.core
        do {
            let model = try await Workspace.background {
                try Workspace.decode(RediscoveryResponse.self, core.rediscover())
            }
            guard !Task.isCancelled else { return }
            state.model = model
            state.failed = false
        } catch {
            guard !Task.isCancelled else { return }
            state.failed = true
        }
    }
}
