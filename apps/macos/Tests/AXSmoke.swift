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
        testTreeBounds()
        print("AX tree bounds and sanitized diagnostics: passed")
        print("AX permission, revocation, signature and paused state fixtures: passed")
    }

    static func testTreeBounds() {
        var depths: [Int] = []
        let deep = AXTreeWalker<String>(
            limits: AXTreeLimits(nodes: 100, depth: 3, seconds: 1),
            children: { value, _ in [value] },
            clock: { 0 }
        )
        let diagnostic = deep.inspect("fixture private text") { _, depth in
            depths.append(depth)
            return true
        }
        precondition(depths == [0, 1, 2, 3])
        precondition(diagnostic.truncated && !diagnostic.summary.contains("private text"))

        let wide = AXTreeWalker<Int>(
            limits: AXTreeLimits(nodes: 5, depth: 10, seconds: 1),
            children: { _, limit in Array(0..<limit) },
            clock: { 0 }
        )
        precondition(wide.inspect(0) { _, _ in true }.visited == 5)
        var seconds = 0.0
        let timed = AXTreeWalker<Int>(
            limits: AXTreeLimits(nodes: 100, depth: 10, seconds: 2),
            children: { _, _ in [0] },
            clock: { seconds += 1; return seconds }
        )
        precondition(timed.inspect(0) { _, _ in true }.visited == 1)
    }
}
