import AppKit
import SwiftUI

struct IntelligencePreferences: Codable {
    var provider = "disabled"
    var model = ""
    var local_only = false
    var daily_limit = 10
}

struct IntelligenceJob: Decodable, Identifiable {
    let id: String
    let operation: String
    let state: String
    let attempts: Int
}

struct ProviderInventory: Decodable {
    let kind: String
    let health: String
    let version: String?
    let binary: String?
}

struct IntelligenceSettingsView: View {
    let core: MnemoCore
    @StateObject private var state = Configuration()

    @MainActor
    final class Configuration: ObservableObject {
        @Published var settings = IntelligencePreferences()
        @Published var jobs: [IntelligenceJob] = []
        @Published var providers: [ProviderInventory] = []
        @Published var message: String?
        @Published var busy = false
    }

    var body: some View {
        GroupBox("Intelligence") {
            VStack(alignment: .leading, spacing: 10) {
                Picker("Provider", selection: $state.settings.provider) {
                    Text("Disabled").tag("disabled")
                    Text("Ollama · local").tag("ollama")
                }
                if state.settings.provider == "ollama" {
                    TextField("Installed model name", text: $state.settings.model)
                    Toggle("I disabled cloud features in Ollama", isOn: $state.settings.local_only)
                    Text("Requests use 127.0.0.1 and require a payload preview and individual approval.")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Stepper("Daily attempts: \(state.settings.daily_limit)", value: $state.settings.daily_limit, in: 1...100)
                HStack {
                    Button("Save Intelligence Settings") { Task { await save() } }
                    Button("Check Status") { Task { await load(checkHealth: true) } }
                }
                .disabled(state.busy)
                ForEach(state.providers, id: \.kind) { provider in
                    VStack(alignment: .leading, spacing: 3) {
                        LabeledContent(provider.kind.replacingOccurrences(of: "_", with: " ").capitalized,
                                       value: provider.health.replacingOccurrences(of: "_", with: " ").capitalized)
                        if let version = provider.version { Text(version).font(.caption) }
                        if let binary = provider.binary { Text(binary).font(.caption).textSelection(.enabled) }
                    }
                }
                if !state.jobs.isEmpty {
                    Divider()
                    Text("Recent Jobs").font(.headline)
                    ForEach(state.jobs) { job in
                        HStack {
                            Text(job.operation.replacingOccurrences(of: "_", with: " ").capitalized)
                            Spacer()
                            Text(job.state.replacingOccurrences(of: "_", with: " ").capitalized)
                            if ["queued", "running", "awaiting_consent"].contains(job.state) {
                                Button("Cancel") { Task { await cancel(job.id) } }
                            }
                        }
                    }
                }
                if let message = state.message { Text(message).font(.caption).foregroundStyle(.secondary) }
                Text("Codex and Claude Code generation are blocked. Local transcript import is available separately.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(7)
        }
        .task { await load(checkHealth: false) }
    }

    private func load(checkHealth: Bool) async {
        let core = self.core
        state.busy = true
        defer { state.busy = false }
        do {
            state.settings = try await Workspace.background {
                try Workspace.decode(IntelligencePreferences.self, core.intelligenceSettings())
            }
            state.jobs = try await Workspace.background {
                try Workspace.decode([IntelligenceJob].self, core.intelligenceJobs())
            }
            if checkHealth {
                let providers = ["codex", "claude_code", state.settings.provider]
                state.providers = try await Workspace.background {
                    try providers.map { try Workspace.decode(ProviderInventory.self, core.providerInventory(kind: $0, binary: nil)) }
                }
            }
        } catch { state.message = "Intelligence settings are unavailable." }
    }

    private func save() async {
        let core = self.core
        do {
            let bytes = try JSONEncoder().encode(state.settings)
            let payload = String(decoding: bytes, as: UTF8.self)
            try await Workspace.background { try core.updateIntelligenceSettings(payload: payload) }
            await load(checkHealth: false)
            state.message = "Intelligence settings saved."
        } catch { state.message = "Mnemo couldn’t save these settings." }
    }

    private func cancel(_ id: String) async {
        let core = self.core
        do {
            try await Workspace.background { try core.cancelIntelligenceJob(id: id) }
            await load(checkHealth: false)
        } catch { state.message = "Mnemo couldn’t cancel this job." }
    }
}
