import Foundation

@main
struct CoreSmoke {
    static func main() throws {
        let folder = FileManager.default.temporaryDirectory
            .appendingPathComponent("mnemo-swift-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: folder) }
        let core = try MnemoCore.open(path: folder.appendingPathComponent("test.sqlite").path)
        let id = try core.insertSnapshot(json: #"""
            {
              "schema_version": 1, "provider": "chatgpt", "source_kind": "manual",
              "session_key": "swift-smoke", "observed_at": 0, "completeness": "full",
              "messages": [{"role":"user","text":"Swift interoperability fixture","status":"final"}]
            }
            """#)
        let deadline = Date().addingTimeInterval(5)
        repeat {
            let results = try core.search(text: "interoperability", provider: "chatgpt", from: nil, before: nil, offset: 0)
            if results.contains(id) {
                let detail = try core.conversation(id: id)
                precondition(detail.contains("Swift interoperability fixture"))
                print("Swift-to-Rust insert, indexed search and detail: passed")
                return
            }
            Thread.sleep(forTimeInterval: 0.025)
        } while Date() < deadline
        throw CocoaError(.fileReadUnknown)
    }
}
