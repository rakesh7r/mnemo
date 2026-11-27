import AppKit
import SwiftUI

struct ConversationDetail: Decodable {
    struct Source: Decodable {
        let id: String
        let title: String
        let provider: String
        let source_url: String?
        let created_at: Int64?
        let captured_at: Int64

        var link: URL? {
            guard let source_url, let parts = URLComponents(string: source_url),
                  parts.scheme == "https", parts.port == nil, parts.user == nil, parts.password == nil,
                  parts.query == nil, parts.fragment == nil else { return nil }
            let expected: (String, String)
            switch provider {
            case "chatgpt": expected = ("chatgpt.com", "c")
            case "claude": expected = ("claude.ai", "chat")
            case "gemini": expected = ("gemini.google.com", "app")
            default: return nil
            }
            let route = parts.path.split(separator: "/", omittingEmptySubsequences: false)
            guard parts.host == expected.0, route.count == 3, route[0].isEmpty, route[1] == expected.1,
                  !route[2].isEmpty,
                  route[2].utf8.allSatisfy({ (48...57).contains($0) || (65...90).contains($0)
                      || (97...122).contains($0) || $0 == 45 || $0 == 95 }) else { return nil }
            return parts.url
        }
    }

    struct Turn: Decodable, Identifiable {
        let id: String
        let role: String
        let content: String
        let status: String
        let revision: Int

        var label: String {
            switch role {
            case "user": "User"
            case "assistant": "Assistant"
            default: "Unknown role"
            }
        }
    }

    let conversation: Source
    let messages: [Turn]
}

struct ConversationView: View {
    let core: MnemoCore
    let hit: SearchHit
    let didDelete: () -> Void
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = DetailState()

    @MainActor
    final class DetailState: ObservableObject {
        @Published var detail: ConversationDetail?
        @Published var failed = false
        @Published var confirmDelete = false
        @Published var deleting = false
        @Published var deleteFailed = false
        @Published var boards: [ProjectBoard] = []
        @Published var pin: PinSelection?
        @Published var excerpt = ""
        @Published var message: String?
    }

    struct PinSelection: Identifiable {
        let turn: ConversationDetail.Turn
        let board: ProjectBoard
        var id: String { turn.id + board.id }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(state.detail?.conversation.title ?? hit.title).font(.title2.weight(.semibold))
                    Text(state.detail.flatMap { NativeProvider(rawValue: $0.conversation.provider)?.label }
                         ?? hit.providerLabel).foregroundStyle(.secondary)
                }
                Spacer()
                if let link = state.detail?.conversation.link {
                    Link("Open Original", destination: link)
                }
                if state.detail != nil {
                    Button("Delete…", role: .destructive) { state.confirmDelete = true }
                        .disabled(state.deleting)
                }
                if !state.boards.isEmpty {
                    Menu("Save to Board") {
                        ForEach(state.boards) { board in
                            Button(board.title) { Task { await link(board) } }
                        }
                    }
                }
                if state.detail != nil {
                    Menu("Privacy") {
                        Button("Exclude from Intelligence") { Task { await setExcluded(true) } }
                        Button("Allow for Intelligence") { Task { await setExcluded(false) } }
                    }
                }
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            .padding(20)
            Divider()
            if let message = state.message {
                Text(message).font(.caption).foregroundStyle(.secondary).padding(.horizontal, 20)
            }
            if let detail = state.detail {
                ScrollViewReader { scroll in
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 16) {
                            ForEach(detail.messages) { turn in
                                turnCard(turn).id(turn.id)
                            }
                        }
                        .padding(20)
                    }
                    .onAppear { scroll.scrollTo(hit.message_id, anchor: .center) }
                }
            } else if state.failed {
                ContentUnavailableView("Conversation unavailable", systemImage: "exclamationmark.bubble")
            } else {
                ProgressView("Loading conversation…").frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(minWidth: 690, minHeight: 460)
        .sheet(item: $state.pin) { pin in pinSheet(pin) }
        .confirmationDialog("Delete this local conversation?", isPresented: $state.confirmDelete) {
            Button("Delete Conversation", role: .destructive) { Task { await delete() } }
            Button("Cancel", role: .cancel) {}
        }
        .alert("Conversation couldn’t be deleted", isPresented: $state.deleteFailed) {
            Button("OK", role: .cancel) {}
        }
        .task {
            let id = hit.conversation_id
            let core = self.core
            do {
                state.detail = try await Workspace.background {
                    try Workspace.decode(ConversationDetail.self, core.conversation(id: id))
                }
                state.boards = try await Workspace.background {
                    try Workspace.decode(BoardLibrary.self, core.boardLibrary(archived: false)).boards
                }
            } catch {
                state.failed = true
            }
        }
    }

    private func pinSheet(_ pin: PinSelection) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Pin an excerpt to \(pin.board.title)").font(.title2.weight(.semibold))
            Text("Keep the exact passage you want to save.")
            TextEditor(text: $state.excerpt).border(.quaternary)
            if let message = state.message { Text(message).font(.caption).foregroundStyle(.secondary) }
            HStack {
                Spacer()
                Button("Cancel") { state.pin = nil }.keyboardShortcut(.cancelAction)
                Button("Pin Excerpt") { Task { await savePin(pin) } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(state.excerpt.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 560, height: 330)
    }

    private func setExcluded(_ excluded: Bool) async {
        let core = self.core
        let id = hit.conversation_id
        do {
            try await Workspace.background { try core.excludeIntelligenceSource(conversation: id, excluded: excluded) }
            state.message = excluded ? "This conversation is excluded from intelligence requests."
                : "This conversation can be selected for an approved request."
        } catch { state.message = "Mnemo couldn’t save this privacy setting." }
    }

    private func link(_ board: ProjectBoard) async {
        do {
            _ = try await workspaceAction(core, ["action": "membership", "board": board.id,
                                                 "conversation": hit.conversation_id, "included": true])
            state.message = "Saved to \(board.title)."
        } catch {
            state.message = "Mnemo couldn’t save this conversation to the board."
        }
    }

    private func savePin(_ pin: PinSelection) async {
        let text = pin.turn.content
        let excerpt = state.excerpt
        guard !excerpt.isEmpty, let range = text.range(of: excerpt, options: .literal),
              let afterFirst = text.unicodeScalars.index(range.lowerBound, offsetBy: 1, limitedBy: text.endIndex),
              text[afterFirst...].range(of: excerpt, options: .literal) == nil
        else {
            state.message = "Choose a passage that occurs exactly once in this message."
            return
        }
        let span = SourceSpan(message_id: pin.turn.id, revision: pin.turn.revision,
                              start_offset: text.unicodeScalars.distance(from: text.startIndex, to: range.lowerBound),
                              end_offset: text.unicodeScalars.distance(from: text.startIndex, to: range.upperBound))
        do {
            _ = try await workspaceAction(core, ["action": "pin", "board": pin.board.id, "span": span.payload])
            state.message = "Excerpt pinned to \(pin.board.title)."
            state.pin = nil
        } catch {
            state.message = "Mnemo couldn’t pin this excerpt. Reopen the message if it was edited."
        }
    }

    private func delete() async {
        let core = self.core
        let id = hit.conversation_id
        state.deleting = true
        defer { state.deleting = false }
        do {
            try await Workspace.background { try core.deleteConversation(id: id) }
            didDelete()
            dismiss()
        } catch {
            state.deleteFailed = true
        }
    }

    private func turnCard(_ turn: ConversationDetail.Turn) -> some View {
        VStack(alignment: .leading, spacing: 9) {
            HStack {
                Text(turn.label).font(.headline)
                if turn.status != "final" {
                    Text(turn.status.capitalized).font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if !state.boards.isEmpty {
                    Menu("Pin Excerpt") {
                        ForEach(state.boards) { board in
                            Button(board.title) {
                                state.excerpt = turn.content
                                state.pin = PinSelection(turn: turn, board: board)
                            }
                        }
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
                Button("Copy", systemImage: "document.on.document") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(turn.content, forType: .string)
                }
                .labelStyle(.iconOnly)
                .help("Copy original text")
                .accessibilityLabel("Copy \(turn.label) message")
            }
            ForEach(Array(blocks(turn.content).enumerated()), id: \.offset) { _, block in
                if block.code {
                    ScrollView(.horizontal) {
                        Text(verbatim: block.text)
                            .font(.system(.body, design: .monospaced))
                            .padding(9)
                    }
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 7))
                } else {
                    Text(verbatim: block.text)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .textSelection(.enabled)
        }
        .padding(14)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
    }

    private func blocks(_ text: String) -> [(code: Bool, text: String)] {
        var blocks: [(Bool, String)] = []
        var current: [Substring] = []
        var code = false
        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.hasPrefix("```") {
                if !current.isEmpty { blocks.append((code, current.joined(separator: "\n"))) }
                current.removeAll(keepingCapacity: true)
                code.toggle()
            } else {
                current.append(line)
            }
        }
        if !current.isEmpty { blocks.append((code, current.joined(separator: "\n"))) }
        return blocks
    }
}
