import ApplicationServices
import Foundation

struct NativeCaptureSchedule {
    private var nextPoll = TimeInterval.zero
    private var debounced: TimeInterval?
    private var answers: [String: (String, TimeInterval)] = [:]

    mutating func notify(at time: TimeInterval) {
        debounced = time + 0.3
    }

    mutating func shouldInspect(at time: TimeInterval) -> Bool {
        if let debounced, time < debounced { return false }
        guard debounced != nil || time >= nextPoll else { return false }
        debounced = nil
        nextPoll = time + 2
        return true
    }

    mutating func status(for turn: NativeTurn, at time: TimeInterval) -> String {
        guard turn.role == .assistant else { return "final" }
        if let (previous, since) = answers[turn.key], previous == turn.text {
            return time - since >= 2 ? "final" : "streaming"
        }
        answers[turn.key] = (turn.text, time)
        return "streaming"
    }
}

final class NativeCaptureScheduler {
    struct Session: Equatable {
        let provider: NativeProvider
        let key: String
        let generation: UInt64
        let pid: pid_t
    }

    private let lock = NSLock()
    private var selected: Session?
    private var thread: Thread?

    func start(
        session: Session,
        adapter: some NativeAXAdapter,
        discovery: AXDiscovery = .system,
        receive: @escaping (String, UInt64) -> Void
    ) {
        stop()
        guard adapter.provider == session.provider, adapter.verifiedLayout != nil else { return }
        lock.lock()
        selected = session
        let worker = Thread { [weak self] in
            var schedule = NativeCaptureSchedule()
            var observer: NativeAXObserver?
            var window: AXUIElement?
            while !Thread.current.isCancelled {
                guard self?.isCurrent(session) == true else { return }
                let (_, foreground) = discovery.inspect(provider: session.provider, enabled: true, paused: false)
                guard foreground?.pid == session.pid else { return }
                let timestamp = ProcessInfo.processInfo.systemUptime
                if observer == nil {
                    observer = NativeAXObserver(pid: session.pid) {
                        schedule.notify(at: ProcessInfo.processInfo.systemUptime)
                    }
                }
                if schedule.shouldInspect(at: timestamp),
                   let focused = NativeAXTree.focusedWindow(pid: session.pid) {
                    if let window, !CFEqual(window, focused) { return }
                    window = focused
                    let (_, turns) = adapter.inspect(window: focused, sessionOptIn: true)
                    if !turns.isEmpty, self?.isCurrent(session) == true,
                       discovery.inspect(provider: session.provider, enabled: true, paused: false).1?.pid == session.pid {
                        let snapshot = Snapshot(
                            provider: session.provider.rawValue, session_key: session.key,
                            observed_at: Int64(Date().timeIntervalSince1970 * 1_000),
                            messages: turns.map { turn in
                                Snapshot.Turn(
                                    source_message_key: turn.key, role: turn.role,
                                    text: turn.text, status: schedule.status(for: turn, at: timestamp)
                                )
                            }
                        )
                        if let bytes = try? JSONEncoder().encode(snapshot), bytes.count <= 8 * 1024 * 1024,
                           let json = String(data: bytes, encoding: .utf8) {
                            receive(json, session.generation)
                        }
                    }
                }
                RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.1))
                if observer == nil { Thread.sleep(forTimeInterval: 0.1) }
            }
        }
        thread = worker
        lock.unlock()
        worker.start()
    }

    func stop() {
        lock.lock()
        defer { lock.unlock() }
        selected = nil
        thread?.cancel()
        thread = nil
    }

    private func isCurrent(_ session: Session) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return selected == session
    }

    deinit { stop() }

    private struct Snapshot: Encodable {
        struct Turn: Encodable {
            let source_message_key: String
            let role: NativeTurn.Role
            let text: String
            let status: String
        }

        let schema_version = 1
        let provider: String
        let source_kind = "native"
        let session_key: String
        let observed_at: Int64
        let completeness = "partial"
        let messages: [Turn]
    }
}
