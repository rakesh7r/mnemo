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
        precondition(GeminiAXAdapter().provider == .gemini && GeminiAXAdapter().verifiedLayout == nil)
        precondition(discovery.inspect(provider: .claude, enabled: true, paused: true).0 == .paused)
        testTreeBounds()
        testChatGPTExtraction()
        testClaudeExtraction()
        testNativeSchedule()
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

    static func testChatGPTExtraction() {
        precondition(ChatGPTAXAdapter().verifiedLayout == nil)
        var fixture = NativeAXExtractor(layout: NativeAXLayout(
            transcriptIdentifier: "fixture-chatgpt", userPrefix: "fixture-user-", assistantPrefix: "fixture-ai-"
        ))
        _ = fixture.accept(depth: 0, role: "AXGroup", identifier: "fixture-chatgpt") {
            fatalError("Read an unrelated value")
        }
        _ = fixture.accept(depth: 1, role: "AXTextArea", identifier: "fixture-user-draft") {
            fatalError("Read a draft")
        }
        _ = fixture.accept(depth: 1, role: "AXStaticText", identifier: "fixture-user-1") {
            "How does a fixture work?"
        }
        _ = fixture.accept(depth: 1, role: "AXStaticText", identifier: "fixture-ai-1") {
            "This is the synthetic answer."
        }
        _ = fixture.accept(depth: 0, role: "AXStaticText", identifier: "fixture-ai-settings") {
            fatalError("Read text outside the transcript")
        }
        precondition(fixture.turns.map(\.role) == [.user, .assistant])
        precondition(fixture.turns.last?.text == "This is the synthetic answer.")
        print("ChatGPT synthetic role extraction and draft exclusion: passed")
    }

    static func testClaudeExtraction() {
        precondition(ClaudeAXAdapter().verifiedLayout == nil)
        var fixture = NativeAXExtractor(layout: NativeAXLayout(
            transcriptIdentifier: "fixture-claude", userPrefix: "fixture-human-", assistantPrefix: "fixture-model-"
        ))
        _ = fixture.accept(depth: 1, role: "AXGroup", identifier: "unknown-transcript") { nil }
        _ = fixture.accept(depth: 2, role: "AXStaticText", identifier: "fixture-model-unrelated") {
            fatalError("Read unknown structure")
        }
        precondition(fixture.turns.isEmpty)
        _ = fixture.accept(depth: 1, role: "AXGroup", identifier: "fixture-claude") { nil }
        _ = fixture.accept(depth: 2, role: "AXStaticText", identifier: "fixture-human-1") { "Fixture question" }
        _ = fixture.accept(depth: 2, role: "AXStaticText", identifier: "fixture-model-1") { "Fixture answer" }
        precondition(fixture.turns.map(\.role) == [.user, .assistant])
        print("Claude synthetic role extraction and unknown layout rejection: passed")
    }

    static func testNativeSchedule() {
        var schedule = NativeCaptureSchedule()
        precondition(schedule.shouldInspect(at: 0))
        precondition(!schedule.shouldInspect(at: 1))
        schedule.notify(at: 1)
        schedule.notify(at: 1.2)
        precondition(!schedule.shouldInspect(at: 1.4))
        precondition(schedule.shouldInspect(at: 1.5))

        let answer = NativeTurn(key: "test", role: .assistant, text: "A")
        let revised = NativeTurn(key: "test", role: .assistant, text: "A reply")
        precondition(schedule.status(for: answer, at: 10) == "streaming")
        precondition(schedule.status(for: answer, at: 12) == "final")
        precondition(schedule.status(for: revised, at: 12.1) == "streaming")
        print("Native polling, debounce and streaming fixtures: passed")
    }
}
