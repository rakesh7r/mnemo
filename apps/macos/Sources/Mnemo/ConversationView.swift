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
    @Environment(\.dismiss) private var dismiss
    @StateObject private var state = DetailState()

    @MainActor
    final class DetailState: ObservableObject {
        @Published var detail: ConversationDetail?
        @Published var failed = false
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .top) {
                VStack(alignment: .leading, spacing: 5) {
                    Text(state.detail?.conversation.title ?? hit.title).font(.title2.weight(.semibold))
                    Text(hit.providerLabel).foregroundStyle(.secondary)
                }
                Spacer()
                if let link = state.detail?.conversation.link {
                    Link("Open Original", destination: link)
                }
                Button("Done") { dismiss() }.keyboardShortcut(.cancelAction)
            }
            .padding(20)
            Divider()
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
        .task {
            let id = hit.conversation_id
            let core = self.core
            do {
                state.detail = try await Workspace.background {
                    try Workspace.decode(ConversationDetail.self, core.conversation(id: id))
                }
            } catch {
                state.failed = true
            }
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
