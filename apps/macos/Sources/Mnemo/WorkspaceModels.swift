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
