import SwiftUI

struct WorkspaceView: View {
    @ObservedObject var workspace: Workspace

    var body: some View {
        NavigationSplitView {
            List(selection: $workspace.destination) {
                Label("Search", systemImage: "magnifyingglass").tag(WorkspaceDestination.search)
                Label("Boards", systemImage: "rectangle.grid.1x2").tag(WorkspaceDestination.boards)
                Label("Rediscover", systemImage: "clock.arrow.circlepath").tag(WorkspaceDestination.rediscover)
                Label("Settings", systemImage: "gearshape").tag(WorkspaceDestination.settings)
            }
            .navigationSplitViewColumnWidth(min: 170, ideal: 205)
        } detail: {
            switch workspace.destination ?? .search {
            case .search:
                if let core = workspace.core {
                    SearchView(core: core, dataRevision: workspace.searchRevision) {
                        workspace.showsImport = true
                    }
                } else {
                    ProgressView("Opening local workspace…")
                }
            case .boards:
                if let core = workspace.core { BoardsView(core: core, workspace: workspace) }
                else { ProgressView("Opening local workspace…") }
            case .rediscover:
                if let core = workspace.core { RediscoverView(core: core, workspace: workspace) }
                else { ProgressView("Opening local workspace…") }
            case .settings:
                settings
            }
        }
        .sheet(isPresented: $workspace.showsImport) {
            if let core = workspace.core {
                ImportView(core: core) { workspace.searchRevision += 1 }
            }
        }
        .alert("Mnemo", isPresented: Binding(get: { workspace.error != nil }, set: {
            if !$0 { workspace.error = nil }
        })) {
            Button("OK") { workspace.error = nil }
        } message: {
            Text(workspace.error ?? "")
        }
    }

    private var settings: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                Label("Local workspace", systemImage: "internaldrive")
                    .font(.callout.weight(.semibold))
                    .foregroundStyle(.secondary)
                Text("Keep your AI conversations.")
                    .font(.system(size: 34, weight: .semibold))
                Text("Mnemo stores conversations and search indexes on this Mac. Capture starts paused and requires you to choose a source. Native capture requires Accessibility permission. Automatic capture is limited to verified layouts and explicitly selected sessions.")
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
                if let core = workspace.core {
                    captureSettings
                    CLISettingsView(core: core, workspace: workspace)
                    IntelligenceSettingsView(core: core)
                    LauncherSettingsView(settings: workspace.launcher)
                    DiagnosticsView(core: core, deleteAll: { try await workspace.deleteAll() })
                    Button("Import Conversations…") { workspace.showsImport = true }
                } else if workspace.error == nil {
                    ProgressView("Opening local workspace…")
                }
            }
            .frame(maxWidth: 640, alignment: .leading)
            .padding(36)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .navigationTitle("Settings")
    }

    private var captureSettings: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Capture").font(.title2.weight(.semibold))
            LabeledContent("Accessibility", value: workspace.permission ? "Allowed" : "Permission needed")
            HStack {
                Button("Request Accessibility Access") { workspace.requestPermission() }
                Button("Check Status") { workspace.refreshPermission() }
            }
            Divider()
            ForEach(NativeProvider.allCases, id: \.self) { provider in
                Toggle("Allow browser capture for \(provider.label)", isOn: Binding(
                    get: { workspace.consent.sources[provider.rawValue] == "browser" },
                    set: { enabled in
                        Task { await workspace.selectSource(enabled ? "browser" : nil, provider: provider) }
                    }
                ))
                .disabled(!workspace.browserAvailable || workspace.captureBusy)
            }
            Text(workspace.browserAvailable
                 ? "Select a non-private conversation in the extension to start capture. Native capture awaits live verification."
                 : "The local browser bridge is unavailable. Imports and local search are available.")
                .font(.caption)
                .foregroundStyle(.secondary)
            LabeledContent("Global capture", value: workspace.consent.paused ? "Paused" : "Enabled")
            if workspace.core != nil {
                Button(workspace.consent.paused ? "Resume Capture" : "Pause Capture") {
                    Task { await workspace.setPaused(!workspace.consent.paused) }
                }
                .disabled(workspace.captureBusy)
            }
        }
        .padding(20)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 14))
    }
}

extension NativeProvider {
    var label: String {
        switch self {
        case .chatgpt: "ChatGPT"
        case .claude: "Claude"
        case .gemini: "Gemini"
        }
    }
}
