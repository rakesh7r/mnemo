import ApplicationServices
import Foundation

struct NativeTurn: Equatable {
    enum Role: String, Encodable { case user, assistant }
    let key: String
    let role: Role
    let text: String
}

struct NativeAXLayout {
    let transcriptIdentifier: String
    let userPrefix: String
    let assistantPrefix: String
}

struct NativeAXExtractor {
    let layout: NativeAXLayout
    private var transcriptDepth: Int?
    private var keys = Set<String>()
    private(set) var turns: [NativeTurn] = []

    init(layout: NativeAXLayout) {
        self.layout = layout
    }

    mutating func accept(depth: Int, role: String?, identifier: String?, readValue: () -> String?) -> Bool {
        if let transcriptDepth, depth <= transcriptDepth { self.transcriptDepth = nil }
        if identifier == layout.transcriptIdentifier && role == (kAXGroupRole as String) {
            transcriptDepth = depth
            return true
        }
        guard transcriptDepth != nil, role == (kAXStaticTextRole as String), let identifier else {
            return role != (kAXTextAreaRole as String) && role != (kAXTextFieldRole as String)
        }
        let speaker: NativeTurn.Role
        if identifier.hasPrefix(layout.userPrefix) {
            speaker = .user
        } else if identifier.hasPrefix(layout.assistantPrefix) {
            speaker = .assistant
        } else {
            return false
        }
        guard !keys.contains(identifier), identifier.utf8.count <= 512,
              let text = readValue(), !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              text.utf8.count <= 1_000_000 else { return false }
        keys.insert(identifier)
        turns.append(NativeTurn(key: identifier, role: speaker, text: text))
        return false
    }
}

protocol NativeAXAdapter {
    var provider: NativeProvider { get }
    var verifiedLayout: NativeAXLayout? { get }
}

extension NativeAXAdapter {
    func inspect(window: AXUIElement, sessionOptIn: Bool) -> (NativeStatus, [NativeTurn]) {
        guard sessionOptIn else { return (.paused, []) }
        guard let verifiedLayout else { return (.unsupported, []) }
        var extractor = NativeAXExtractor(layout: verifiedLayout)
        _ = NativeAXTree.inspect(window: window) { element, depth in
            extractor.accept(
                depth: depth,
                role: NativeAXTree.textAttribute(kAXRoleAttribute as String, of: element),
                identifier: NativeAXTree.textAttribute(kAXIdentifierAttribute as String, of: element)
            ) {
                NativeAXTree.textAttribute(kAXValueAttribute as String, of: element)
            }
        }
        return extractor.turns.isEmpty ? (.unsupported, []) : (.partial, extractor.turns)
    }
}

struct ChatGPTAXAdapter: NativeAXAdapter {
    let provider = NativeProvider.chatgpt
    let verifiedLayout: NativeAXLayout? = nil
}
