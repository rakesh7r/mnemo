import Foundation

struct ProjectBoard: Decodable, Identifiable {
    let id: String
    let title: String
    let description: String
    let color: String
    let updated_at: Int64
    let archived_at: Int64?
}

struct SuggestedBoard: Decodable, Identifiable {
    let id: String
    let title: String
    let members: [[String]]
}

struct BoardLibrary: Decodable {
    let boards: [ProjectBoard]
    let suggestions: [SuggestedBoard]
}

struct LocalRediscoveryItem: Decodable, Identifiable {
    let fingerprint: String
    let board_id: String
    let board_title: String
    let item_id: String?
    let conversation_id: String?
    let title: String
    let reason: String
    let activity: Int64
    let due_at: Int64?

    var id: String { fingerprint }
}

struct RediscoveryResponse: Decodable {
    struct Sections: Decodable {
        let dormant: [LocalRediscoveryItem]
        let tasks: [LocalRediscoveryItem]
        let related: [LocalRediscoveryItem]
    }

    struct Suppression: Decodable, Identifiable {
        let fingerprint: String
        let state: String
        let snoozed_until: Int64?
        var id: String { fingerprint }
    }

    let items: Sections
    let suppressed: [Suppression]
}

@MainActor
func workspaceAction(_ core: MnemoCore, _ value: [String: Any]) async throws -> String? {
    let data = try JSONSerialization.data(withJSONObject: value)
    let payload = String(decoding: data, as: UTF8.self)
    return try await Workspace.background {
        try Workspace.decode(String?.self, core.workspaceAction(payload: payload))
    }
}

func workspaceDate(_ value: Int64) -> Date {
    Date(timeIntervalSince1970: Double(value) / 1_000)
}

struct BoardConversation: Decodable, Identifiable {
    let id: String
    let provider: String
    let source_kind: String
    let title: String
    let created_at: Int64?
    let captured_at: Int64

    var hit: SearchHit {
        SearchHit(conversation_id: id, message_id: "", provider: provider, source_kind: source_kind,
                  title: title, date: created_at ?? captured_at, snippet: "")
    }
}

struct SourceSpan: Decodable {
    let message_id: String
    let revision: Int
    let start_offset: Int
    let end_offset: Int

    var payload: [String: Any] {
        ["message_id": message_id, "revision": revision, "start_offset": start_offset, "end_offset": end_offset]
    }
}

struct BoardExcerpt: Decodable, Identifiable {
    let id: String
    let span: SourceSpan
    let conversation_id: String
    let text: String?
    let stale: Bool
}

struct WorkspaceCard: Decodable, Identifiable {
    let id: String
    let kind: String
    let title: String
    let body: String
    let origin: String
    let review_state: String
    let task_state: String?
    let due_at: Int64?
}

struct BoardTimelineEntry: Decodable, Identifiable {
    let id: String
    let kind: String
    let title: String
    let timestamp: Int64
    let date_basis: String
    let conversation_id: String?
    let item_id: String?

    var label: String {
        switch kind {
        case "membership": "Added to board"
        case "knowledge": "Confirmed card"
        default: date_basis == "capture_time" ? "Capture time · original date unknown" : "Original source date"
        }
    }
}

struct BoardDetails: Decodable {
    struct Overview: Decodable {
        struct Line: Decodable { let text: String; let evidence: [SourceSpan] }
        let conversation_count: Int
        let pin_count: Int
        let confirmed_count: Int
        let open_tasks: Int
        let recent_titles: [String]
        let summary: [Line]?
    }

    let board: ProjectBoard
    let conversations: [BoardConversation]
    let pins: [BoardExcerpt]
    let items: [WorkspaceCard]
    let tasks: [WorkspaceCard]
    let overview: Overview
    let timeline: [BoardTimelineEntry]
}

struct BoardMatches: Decodable {
    struct Note: Decodable { let item: WorkspaceCard }
    let conversations: [SearchHit]
    let notes: [Note]
    let excerpts: [BoardExcerpt]
}

func localConversationHit(id: String, title: String, message: String = "") -> SearchHit {
    SearchHit(conversation_id: id, message_id: message, provider: "unknown", source_kind: "manual",
              title: title, date: 0, snippet: "")
}
