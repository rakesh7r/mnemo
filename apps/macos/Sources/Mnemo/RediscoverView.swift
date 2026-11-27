import SwiftUI

struct RediscoverView: View {
    let core: MnemoCore
    @ObservedObject var workspace: Workspace
    @StateObject private var state = RediscoverState()

    @MainActor
    final class RediscoverState: ObservableObject {
        @Published var model: RediscoveryResponse?
        @Published var failed = false
        @Published var source: SearchHit?
        @Published var error = false
    }

    var body: some View {
        Group {
            if let model = state.model {
                List {
                    section("Dormant Ideas and Plans", items: model.items.dormant, empty: "No dormant ideas or plans.")
                    section("Open Tasks", items: model.items.tasks, empty: "No confirmed open tasks.")
                    section("Related Conversations", items: model.items.related, empty: "No related conversations yet.")
                    if !model.suppressed.isEmpty {
                        Section("Hidden Suggestions") {
                            ForEach(model.suppressed) { entry in
                                HStack {
                                    if let until = entry.snoozed_until {
                                        Text("Snoozed until \(workspaceDate(until).formatted(date: .abbreviated, time: .omitted))")
                                    } else { Text("Dismissed suggestion") }
                                    Spacer()
                                    Button("Restore") { Task { await update(["action": "restore", "fingerprint": entry.fingerprint]) } }
                                }
                            }
                        }
                    }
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
        .sheet(item: $state.source) { hit in
            ConversationView(core: core, hit: hit) { Task { await reload() } }
        }
        .alert("Rediscover update failed", isPresented: $state.error) { Button("OK") {} }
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
                    if let chat = item.conversation_id {
                        Button("Open Source") { state.source = localConversationHit(id: chat, title: item.title) }
                        Button("Save to Board") {
                            Task { await update(["action": "membership", "board": item.board_id,
                                                 "conversation": chat, "included": true]) }
                        }
                    } else {
                        Button(item.board_title) {
                            workspace.boardID = item.board_id
                            workspace.destination = .boards
                        }
                    }
                    Menu("Actions") {
                        Button("Snooze 7 Days") { Task { await suppress(item, days: 7) } }
                        Button("Snooze 30 Days") { Task { await suppress(item, days: 30) } }
                        Button("Dismiss") { Task { await suppress(item, days: nil) } }
                    }
                }
                .padding(.vertical, 5)
            }
        }
    }

    private func suppress(_ item: LocalRediscoveryItem, days: Int?) async {
        var action: [String: Any] = ["action": "suppress", "fingerprint": item.fingerprint]
        if let days { action["days"] = days }
        await update(action)
    }

    private func update(_ action: [String: Any]) async {
        do {
            _ = try await workspaceAction(core, action)
            await reload()
        } catch { state.error = true }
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
