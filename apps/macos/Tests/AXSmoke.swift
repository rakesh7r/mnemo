import Foundation

@main
struct AXSmoke {
    static func main() {
        var trusted = false
        var verified = true
        var inspections = 0
        let discovery = AXDiscovery(
            trusted: { trusted },
            foreground: {
                inspections += 1
                return RunningApplicationIdentity(bundleID: "com.anthropic.claudefordesktop", pid: 42)
            },
            verify: { _, _ in verified }
        )
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: false).0 == .permissionNeeded)
        precondition(inspections == 0)
        trusted = true
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: false).1?.pid == 42)
        trusted = false
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: false).1 == nil)
        precondition(inspections == 1)
        trusted = true
        verified = false
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: false).0 == .unsupported)
        precondition(discovery.inspect(provider: .gemini, enabled: true, paused: false).0 == .unavailable)
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: true).0 == .paused)
        print("AX permission, revocation, signature and paused state fixtures: passed")
    }
}
