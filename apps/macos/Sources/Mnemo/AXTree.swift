import ApplicationServices
import Foundation

struct AXTreeLimits {
    let nodes: Int
    let depth: Int
    let seconds: TimeInterval

    static let capture = AXTreeLimits(nodes: 5_000, depth: 60, seconds: 2)
}

struct AXTreeDiagnostics {
    var visited = 0
    var truncated = false

    var summary: String { "Visited \(visited) nodes. Truncated: \(truncated)." }
}

struct AXTreeWalker<Node> {
    let limits: AXTreeLimits
    let children: (Node, Int) -> [Node]
    let clock: () -> TimeInterval

    func inspect(_ root: Node, visit: (Node, Int) -> Bool) -> AXTreeDiagnostics {
        let deadline = clock() + limits.seconds
        var diagnostics = AXTreeDiagnostics()
        var pending = [(root, 0)]
        while let (node, depth) = pending.popLast() {
            guard diagnostics.visited < limits.nodes, clock() < deadline else {
                diagnostics.truncated = true
                break
            }
            diagnostics.visited += 1
            guard visit(node, depth) else { continue }
            let remaining = max(0, limits.nodes - diagnostics.visited - pending.count)
            guard depth < limits.depth, remaining > 0 else {
                diagnostics.truncated = true
                continue
            }
            let descendants = children(node, remaining + 1)
            if descendants.count > remaining { diagnostics.truncated = true }
            for descendant in descendants.prefix(remaining).reversed() {
                pending.append((descendant, depth + 1))
            }
        }
        return diagnostics
    }
}

enum NativeAXTree {
    static func focusedWindow(pid: pid_t) -> AXUIElement? {
        guard AXIsProcessTrusted() else { return nil }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.10)
        var window: CFTypeRef?
        guard AXUIElementCopyAttributeValue(app, kAXFocusedWindowAttribute as CFString, &window) == .success,
              let window, CFGetTypeID(window) == AXUIElementGetTypeID() else { return nil }
        return (window as! AXUIElement)
    }

    static func inspect(
        window: AXUIElement,
        limits: AXTreeLimits = .capture,
        visit: (AXUIElement, Int) -> Bool
    ) -> AXTreeDiagnostics {
        let walker = AXTreeWalker<AXUIElement>(limits: limits, children: { node, limit in
            var values: CFArray?
            AXUIElementSetMessagingTimeout(node, 0.10)
            let result = AXUIElementCopyAttributeValues(node, kAXChildrenAttribute as CFString, 0, limit, &values)
            guard result == .success else { return [] }
            return values as? [AXUIElement] ?? []
        }, clock: { ProcessInfo.processInfo.systemUptime })
        return walker.inspect(window, visit: visit)
    }

    static func textAttribute(_ attribute: String, of node: AXUIElement) -> String? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(node, attribute as CFString, &value) == .success else { return nil }
        return value as? String
    }
}

final class NativeAXObserver {
    private var observer: AXObserver?
    private var runLoop: CFRunLoop?
    private let changed: () -> Void

    init?(pid: pid_t, changed: @escaping () -> Void) {
        guard AXIsProcessTrusted() else { return nil }
        self.changed = changed
        var value: AXObserver?
        let result = AXObserverCreate(pid, { _, _, _, context in
            guard let context else { return }
            Unmanaged<NativeAXObserver>.fromOpaque(context).takeUnretainedValue().changed()
        }, &value)
        guard result == .success, let value else { return nil }
        let app = AXUIElementCreateApplication(pid)
        let context = Unmanaged.passUnretained(self).toOpaque()
        let supported = [kAXFocusedWindowChangedNotification, kAXValueChangedNotification,
                         kAXLayoutChangedNotification].map { name in
            AXObserverAddNotification(value, app, name as CFString, context) == .success
        }
        guard supported.contains(true) else { return nil }
        let loop = CFRunLoopGetCurrent()
        CFRunLoopAddSource(loop, AXObserverGetRunLoopSource(value), .defaultMode)
        observer = value
        runLoop = loop
    }

    deinit {
        if let observer, let runLoop {
            CFRunLoopRemoveSource(runLoop, AXObserverGetRunLoopSource(observer), .defaultMode)
        }
    }
}
