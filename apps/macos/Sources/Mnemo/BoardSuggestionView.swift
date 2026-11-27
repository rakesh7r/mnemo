import SwiftUI

struct BoardSuggestionView: View {
    let core: MnemoCore
    let suggestion: SuggestedBoard
    let destinations: [ProjectBoard]
    let accepted: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = SuggestionState()

    @MainActor
    final class SuggestionState: ObservableObject {
        @Published var name = ""
        @Published var target = ""
        @Published var selected: Set<String> = []
        @Published var failed = false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Review Board Suggestion").font(.title2.weight(.semibold))
            Picker("Destination", selection: $state.target) {
                Text("New board").tag("")
                ForEach(destinations) { board in Text(board.title).tag(board.id) }
            }
            if state.target.isEmpty { TextField("Name", text: $state.name) }
            List(suggestion.members, id: \.self) { source in
                if let id = source.first, let title = source.last {
                    Toggle(title, isOn: Binding(get: { state.selected.contains(id) }, set: { selected in
                        if selected { state.selected.insert(id) } else { state.selected.remove(id) }
                    }))
                }
            }
            if state.failed { Text("Couldn’t update the suggestion.").foregroundStyle(.secondary) }
            HStack {
                Button("Dismiss Suggestion") { Task { await reject() } }
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button(state.target.isEmpty ? "Create Board" : "Add to Board") { Task { await accept() } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(state.selected.isEmpty || (state.target.isEmpty && state.name.isEmpty))
            }
        }
        .padding(20)
        .frame(width: 580, height: 430)
        .onAppear {
            state.name = suggestion.title
            state.selected = Set(suggestion.members.compactMap(\.first))
        }
    }

    private func accept() async {
        var action: [String: Any] = ["action": "suggestion_accept", "id": suggestion.id,
                                     "selected": state.selected.sorted(), "title": state.name]
        if !state.target.isEmpty { action["target"] = state.target }
        do {
            if let id = try await workspaceAction(core, action) {
                dismiss()
                accepted(id)
            }
        } catch { state.failed = true }
    }

    private func reject() async {
        do {
            _ = try await workspaceAction(core, ["action": "suggestion_dismiss", "id": suggestion.id])
            dismiss()
        } catch { state.failed = true }
    }
}
