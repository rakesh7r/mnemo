import AppKit
import ApplicationServices
import Security

enum NativeProvider: String, CaseIterable {
    case chatgpt
    case claude
    case gemini

    var identities: [String: String] {
        switch self {
        case .chatgpt: ["com.openai.codex": "2DC432GLL2"]
        case .claude: ["com.anthropic.claudefordesktop": "Q6L2SF6YDW"]
        case .gemini: [:]
        }
    }
}

enum NativeStatus: String {
    case unavailable
    case permissionNeeded = "permission needed"
    case paused
    case ready
    case partial
    case unsupported
    case error
}

struct RunningApplicationIdentity {
    let bundleID: String
    let pid: pid_t
}

struct AXDiscovery {
    let trusted: () -> Bool
    let foreground: () -> RunningApplicationIdentity?
    let verify: (RunningApplicationIdentity, String) -> Bool

    static let system = AXDiscovery(
        trusted: AXIsProcessTrusted,
        foreground: {
            guard let app = NSWorkspace.shared.frontmostApplication,
                  let bundleID = app.bundleIdentifier, !app.isTerminated else { return nil }
            return RunningApplicationIdentity(bundleID: bundleID, pid: app.processIdentifier)
        },
        verify: { app, teamID in
            let attributes = [kSecGuestAttributePid as String: app.pid] as CFDictionary
            var code: SecCode?
            guard SecCodeCopyGuestWithAttributes(nil, attributes, [], &code) == errSecSuccess,
                  let code else { return false }
            let rule = "identifier \"\(app.bundleID)\" and anchor apple generic and certificate leaf[subject.OU] = \"\(teamID)\""
            var requirement: SecRequirement?
            guard SecRequirementCreateWithString(rule as CFString, [], &requirement) == errSecSuccess,
                  let requirement else { return false }
            return SecCodeCheckValidity(code, [], requirement) == errSecSuccess
        }
    )

    func inspect(provider: NativeProvider, enabled: Bool, paused: Bool) -> (NativeStatus, RunningApplicationIdentity?) {
        guard enabled, !paused else { return (.paused, nil) }
        guard !provider.identities.isEmpty else { return (.unavailable, nil) }
        guard trusted() else { return (.permissionNeeded, nil) }
        guard let app = foreground(),
              let teamID = provider.identities[app.bundleID] else { return (.unavailable, nil) }
        guard verify(app, teamID) else { return (.unsupported, nil) }
        return (.ready, app)
    }

    static func promptForPermission() -> Bool {
        let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
        return AXIsProcessTrustedWithOptions(options)
    }
}
