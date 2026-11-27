import AppKit
import SwiftUI

@main
struct MnemoApp: App {
    @StateObject private var workspace = Workspace()
    @Environment(\.openWindow) private var openWindow

    var body: some Scene {
        Window("Mnemo", id: "workspace") {
            WorkspaceView(workspace: workspace)
                .frame(minWidth: 760, minHeight: 480)
                .task {
                    if !ProcessInfo.processInfo.arguments.contains("--smoke-launch")
                        && !ProcessInfo.processInfo.arguments.contains("--benchmark-idle") {
                        workspace.launcher.start { showWorkspace(.search) }
                    }
                    await workspace.start()
                }
        }
        .defaultSize(width: 1020, height: 680)
        .commands {
            CommandMenu("Workspace") {
                Button("Search") { showWorkspace(.search) }.keyboardShortcut("1")
                Button("Boards") { showWorkspace(.boards) }.keyboardShortcut("2")
                Button("Rediscover") { showWorkspace(.rediscover) }.keyboardShortcut("3")
                Button("Settings") { showWorkspace(.settings) }.keyboardShortcut(",")
            }
        }

        MenuBarExtra {
            Button("Search") { showWorkspace(.search) }
            Button("Boards") { showWorkspace(.boards) }
            Button("Rediscover") { showWorkspace(.rediscover) }
            Button("Import Conversations…") {
                showWorkspace(.search)
                workspace.showsImport = true
            }
            .disabled(workspace.core == nil)
            Button("Capture Settings") { showWorkspace(.settings) }
            Button(workspace.consent.paused ? "Resume Capture" : "Pause Capture") {
                Task { await workspace.setPaused(!workspace.consent.paused) }
            }
            .disabled(workspace.core == nil || workspace.captureBusy || workspace.consent.sources.isEmpty)
            Divider()
            Button("Quit Mnemo") { NSApplication.shared.terminate(nil) }.keyboardShortcut("q")
        } label: {
            Label("Mnemo", systemImage: workspace.consent.paused ? "archivebox" : "archivebox.fill")
        }
    }

    private func showWorkspace(_ destination: WorkspaceDestination) {
        workspace.destination = destination
        openWindow(id: "workspace")
        NSApplication.shared.activate(ignoringOtherApps: true)
    }
}
