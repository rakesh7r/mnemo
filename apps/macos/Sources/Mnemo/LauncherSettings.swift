import Carbon
import ServiceManagement
import SwiftUI

enum SearchShortcut: String, CaseIterable {
    case optionSpace = "Option + Space"
    case controlOptionSpace = "Control + Option + Space"
    case optionShiftSpace = "Option + Shift + Space"
    case disabled = "Disabled"

    var modifiers: UInt32? {
        switch self {
        case .optionSpace: UInt32(optionKey)
        case .controlOptionSpace: UInt32(controlKey | optionKey)
        case .optionShiftSpace: UInt32(optionKey | shiftKey)
        case .disabled: nil
        }
    }
}

@MainActor
final class LauncherSettings: ObservableObject {
    @Published private(set) var shortcut: SearchShortcut
    @Published private(set) var shortcutStatus = ""
    @Published private(set) var loginStatus = ""
    @Published private(set) var loginEnabled = false

    private var hotKey: EventHotKeyRef?
    private var eventHandler: EventHandlerRef?
    private var action: (() -> Void)?
    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        shortcut = defaults.string(forKey: "SearchShortcut").flatMap(SearchShortcut.init(rawValue:)) ?? .optionSpace
    }

    deinit {
        if let hotKey { UnregisterEventHotKey(hotKey) }
        if let eventHandler { RemoveEventHandler(eventHandler) }
    }

    func start(action: @escaping () -> Void) {
        guard self.action == nil else { return }
        self.action = action
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let result = InstallEventHandler(
            GetApplicationEventTarget(), { _, event, context in
                guard let event, let context else { return OSStatus(eventNotHandledErr) }
                var identifier = EventHotKeyID()
                let status = GetEventParameter(event, EventParamName(kEventParamDirectObject),
                    EventParamType(typeEventHotKeyID), nil, MemoryLayout<EventHotKeyID>.size, nil, &identifier)
                guard status == noErr, identifier.signature == 0x4d4e454d, identifier.id == 1
                else { return OSStatus(eventNotHandledErr) }
                MainActor.assumeIsolated {
                    Unmanaged<LauncherSettings>.fromOpaque(context).takeUnretainedValue().action?()
                }
                return noErr
            }, 1, &spec, Unmanaged.passUnretained(self).toOpaque(), &eventHandler
        )
        if result == noErr {
            select(shortcut)
        } else {
            shortcutStatus = "Global shortcut unavailable."
        }
        refreshLogin()
    }

    func select(_ shortcut: SearchShortcut) {
        if let hotKey {
            UnregisterEventHotKey(hotKey)
            self.hotKey = nil
        }
        self.shortcut = shortcut
        defaults.set(shortcut.rawValue, forKey: "SearchShortcut")
        guard let modifiers = shortcut.modifiers else {
            shortcutStatus = "Global shortcut disabled."
            return
        }
        guard eventHandler != nil else {
            shortcutStatus = "Global shortcut unavailable."
            return
        }
        let identifier = EventHotKeyID(signature: 0x4d4e454d, id: 1)
        let result = RegisterEventHotKey(UInt32(kVK_Space), modifiers, identifier, GetApplicationEventTarget(), 0, &hotKey)
        shortcutStatus = result == noErr ? "Global shortcut registered." : "Shortcut unavailable. Choose another combination."
    }

    var canRegisterLogin: Bool { Bundle.main.bundleURL.pathExtension == "app" }

    func setLogin(_ enabled: Bool) {
        guard canRegisterLogin else { return }
        do {
            if enabled { try SMAppService.mainApp.register() }
            else { try SMAppService.mainApp.unregister() }
            refreshLogin()
        } catch {
            refreshLogin()
            loginStatus = "macOS couldn’t change the login item."
        }
    }

    private func refreshLogin() {
        guard canRegisterLogin else {
            loginStatus = "Launch at login requires the Mnemo app bundle."
            return
        }
        switch SMAppService.mainApp.status {
        case .enabled:
            loginEnabled = true
            loginStatus = ""
        case .requiresApproval:
            loginEnabled = false
            loginStatus = "Allow Mnemo under Login Items in System Settings."
        default:
            loginEnabled = false
            loginStatus = ""
        }
    }
}

struct LauncherSettingsView: View {
    @ObservedObject var settings: LauncherSettings

    var body: some View {
        GroupBox("Launch and Shortcuts") {
            VStack(alignment: .leading, spacing: 9) {
                Picker("Open Search", selection: Binding(get: { settings.shortcut }, set: settings.select)) {
                    ForEach(SearchShortcut.allCases, id: \.self) { choice in
                        Text(choice.rawValue).tag(choice)
                    }
                }
                if !settings.shortcutStatus.isEmpty {
                    Text(settings.shortcutStatus).font(.caption).foregroundStyle(.secondary)
                }
                Toggle("Launch at login", isOn: Binding(get: { settings.loginEnabled }, set: settings.setLogin))
                    .disabled(!settings.canRegisterLogin)
                if !settings.loginStatus.isEmpty {
                    Text(settings.loginStatus).font(.caption).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(7)
        }
    }
}
