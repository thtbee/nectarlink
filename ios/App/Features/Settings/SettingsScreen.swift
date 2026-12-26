// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import NectarlinkCore
import NectarlinkDesign
import SwiftUI
import UIKit

struct SettingsScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @AppStorage(RemoteSettings.speedKey) private var speed = RemoteSettings.speedDefault
    @State private var renaming = false

    var body: some View {
        NLScreen(String(localized: "settings.title", defaultValue: "Settings"), large: true) {
            NLSection(String(localized: "settings.pcs", defaultValue: "Your PCs")) {
                ForEach(model.pcs) { pc in
                    NLRow(pc.name, subtitle: "\(pc.systemName) · \(pc.stateText)", icon: pc.kind == .laptop ? .laptop : .pc, accessory: .forward) {
                        router.open(.pc(pc.id))
                    }
                    .accessibilityIdentifier("settings.pc.\(pc.id)")
                }
                NLRow(
                    model.pcs.isEmpty
                        ? String(localized: "pc.pair", defaultValue: "Pair a PC")
                        : String(localized: "pc.pair_another", defaultValue: "Pair another PC"),
                    icon: .pair
                ) { router.sheet = .pair }
                    .accessibilityIdentifier("settings.pair")
            }
            NLSection(String(localized: "settings.this_iphone", defaultValue: "This iPhone")) {
                NLRow(
                    String(localized: "settings.name", defaultValue: "Name"),
                    subtitle: String(localized: "settings.name_why", defaultValue: "What your PCs call it"),
                    icon: .phone, value: model.deviceName, accessory: .forward
                ) { renaming = true }
                    .accessibilityIdentifier("settings.name")
                page(String(localized: "settings.appearance", defaultValue: "Appearance"), .appearance, .appearance)
                page(String(localized: "settings.connection", defaultValue: "Connection"), .wifi, .connection)
                page(String(localized: "settings.files", defaultValue: "Files and history"), .files, .files)
                onPC(String(localized: "on_pc.photos_title", defaultValue: "Photos on the PC"), .photos, .photos)
                page(String(localized: "backup.title", defaultValue: "Photo backup"), .save, .backup)
                onPC(String(localized: "on_pc.contacts_title", defaultValue: "Contacts on the PC"), .contacts, .contacts)
                notifications
                NLRow(
                    String(localized: "settings.language", defaultValue: "Language"), icon: .language,
                    value: Self.language, accessory: .external
                ) { PhoneSettings.open() }
            }
            NLSection(String(localized: "remote.title", defaultValue: "Remote")) {
                NLSliderRow(
                    String(localized: "settings.pointer_speed", defaultValue: "Pointer speed"), icon: .touchpad,
                    value: $speed, in: RemoteSettings.speedRange,
                    format: { "\($0.formatted(.number.precision(.fractionLength(1))))×" }
                )
                .accessibilityIdentifier("settings.speed")
            }
            NLSection {
                page(String(localized: "shortcuts.title", defaultValue: "Shortcuts and Controls"), .shortcuts, .shortcuts)
                page(String(localized: "doctor.title", defaultValue: "Connection Doctor"), .doctor, .doctor)
                page(String(localized: "help.title", defaultValue: "Help"), .help, .help)
                page(String(localized: "report.title", defaultValue: "Report a problem"), .report, .report)
                page(String(localized: "reports.title", defaultValue: "Your reports"), .chat, .yourReports)
                page(String(localized: "about.title", defaultValue: "About"), .about, .about)
            }
        }
        .sheet(isPresented: $renaming) { RenameSheet() }
        .task { await model.notifier.refresh() }
    }

    private func page(_ title: String, _ icon: NLIcon, _ destination: Router.Destination) -> some View {
        NLRow(title, icon: icon, accessory: .forward) { router.open(destination) }
            .accessibilityIdentifier("settings.\(destination)")
    }

    private func onPC(_ title: String, _ icon: NLIcon, _ thing: PCAccess.Thing) -> some View {
        NLRow(
            title, icon: icon,
            value: model.access.isShared(thing) ? String(localized: "settings.on", defaultValue: "On") : String(localized: "settings.off", defaultValue: "Off"),
            accessory: .forward
        ) { router.open(.onPC(thing)) }
            .accessibilityIdentifier("settings.on_pc.\(thing.rawValue)")
    }

    private static var language: String {
        let code = Bundle.main.preferredLocalizations.first ?? "en"
        return Locale.current.localizedString(forIdentifier: code) ?? code
    }

    @ViewBuilder private var notifications: some View {
        let title = String(localized: "settings.notifications", defaultValue: "Notifications")
        switch model.notifier.permission {
        case .allowed:
            NLRow(title, icon: .notifications, value: String(localized: "settings.on", defaultValue: "On"), accessory: .external) { PhoneSettings.openNotifications() }
        case .undecided:
            HStack(spacing: 0) {
                NLRow(title, subtitle: String(localized: "settings.notifications_why", defaultValue: "Hear when your PC sends something"), icon: .notifications)
                NLButton(String(localized: "settings.turn_on", defaultValue: "Turn on"), kind: .secondary, size: .compact) { Task { await model.notifier.ask() } }
                    .padding(.trailing, NLSpace.md)
                    .accessibilityIdentifier("settings.notifications_on")
            }
        case .refused:
            NLRow(title, subtitle: String(localized: "settings.off_in_ios", defaultValue: "Off in iPhone Settings"), icon: .notifications, accessory: .external) { PhoneSettings.openNotifications() }
                .accessibilityIdentifier("settings.notifications_off")
        }
    }
}

/// iOS tells an app only "iPhone", so the name people know it by is set here.
private struct RenameSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var name = ""

    /// As long as a device's name may be on the other side.
    private static let longest = 64

    var body: some View {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        NLSheet(String(localized: "settings.rename", defaultValue: "Name of this iPhone")) {
            NLField(
                String(localized: "settings.name", defaultValue: "Name"), text: $name, prompt: ThisDevice.defaultName,
                error: name.count > Self.longest ? String(localized: "settings.name_long", defaultValue: "Use \(Self.longest) characters at most.") : nil
            )
            .accessibilityIdentifier("rename.field")
        } actions: {
            NLButton(String(localized: "settings.save", defaultValue: "Save"), fills: true) {
                Task { await model.rename(clean) }
                dismiss()
            }
            .disabled(clean.isEmpty || name.count > Self.longest)
        }
        .onAppear { name = model.deviceName }
    }
}

struct AppearanceScreen: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        @Bindable var model = model
        NLScreen(String(localized: "settings.appearance", defaultValue: "Appearance")) {
            NLAppearancePicker($model.appearance)
        }
    }
}

struct ConnectionScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.nlTheme) private var theme
    @State private var isSwitching = false

    var body: some View {
        NLScreen(String(localized: "settings.connection", defaultValue: "Connection")) {
            NLSection(footer: String(localized: "connection.mobile_why", defaultValue: "Your iPhone then reaches your PC over the internet too, encrypted from end to end. Large files can use up your data plan.")) {
                NLToggleRow(
                    String(localized: "connection.mobile", defaultValue: "Connect away from home"), icon: .mobileData,
                    isOn: Binding(get: { model.usesMobileData }, set: { isOn in
                        isSwitching = true
                        Task {
                            await model.setUsesMobileData(isOn)
                            isSwitching = false
                        }
                    }),
                    isLoading: isSwitching
                )
                .accessibilityIdentifier("connection.mobile")
            }
            NLSection {
                switch model.localNetwork {
                case .ok: NLRow(Self.network, icon: .wifi, value: String(localized: "settings.on", defaultValue: "On"))
                case .refused:
                    NLRow(Self.network, subtitle: String(localized: "settings.off_in_ios", defaultValue: "Off in iPhone Settings"), icon: .wifi, accessory: .external) { PhoneSettings.open() }
                case .noWifi:
                    NLRow(Self.network, subtitle: String(localized: "connection.no_wifi", defaultValue: "Not on Wi-Fi"), icon: .wifiOff)
                }
                NLRow(String(localized: "doctor.title", defaultValue: "Connection Doctor"), icon: .doctor, accessory: .forward) { router.open(.doctor) }
            }
            NLText(String(localized: "connection.how", defaultValue: "iPhone pauses NectarLink a few seconds after you leave it. It connects again each time you open it, and what your PC sent meanwhile arrives then."), .footnote)
                .foregroundStyle(theme.colors.textSecondary)
                .padding(.horizontal, NLSpace.md)
        }
    }

    private static var network: String { String(localized: "connection.local", defaultValue: "Local network") }
}

/// Where received files are, and what the iPhone remembers.
struct FilesSettingsScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(Router.self) private var router
    @Environment(\.openURL) private var openURL
    @State private var keepsClips = true
    @State private var days: UInt32 = 30
    @State private var isLoaded = false
    @State private var asksClear = false
    @State private var message: NLMessage?

    private static let choices: [UInt32] = [7, 30, 90, 365]
    nonisolated private static let entries: UInt32 = 5_000

    var body: some View {
        NLScreen(String(localized: "settings.files", defaultValue: "Files and history")) {
            NLSection {
                NLRow(String(localized: "home.received", defaultValue: "Received files"), icon: .receive, accessory: .forward) { router.open(.received) }
                NLRow(String(localized: "files.open", defaultValue: "Show in the Files app"), icon: .folder, accessory: .external) { openFiles() }
            }
            FilesSettings()
            SharedFoldersSection { message = NLMessage($0, isError: true) }
            NLSection(
                String(localized: "files.history", defaultValue: "History"),
                footer: String(localized: "files.history_why", defaultValue: "Kept encrypted on this iPhone, never anywhere else.")
            ) {
                NLToggleRow(String(localized: "clipboard.title", defaultValue: "Clipboard history"), icon: .clipboard, isOn: Binding(get: { keepsClips }, set: { isOn in
                    keepsClips = isOn
                    run { try $0.setClipboardHistoryEnabled(enabled: isOn) }
                }))
                .accessibilityIdentifier("files.clip_history")
                Menu {
                    Picker(selection: Binding(get: { days }, set: { new in
                        days = new
                        run { try $0.setTimelineRetention(maxDays: new, maxEntries: Self.entries) }
                    })) {
                        ForEach(Self.choices, id: \.self) { Text(verbatim: Self.name($0)).tag($0) }
                    } label: { EmptyView() }
                } label: {
                    NLRow(String(localized: "files.keep_timeline", defaultValue: "Keep the Timeline for"), icon: .timeline, value: Self.name(days), accessory: .choose)
                }
                .buttonStyle(NLRowStyle())
            }
            .disabled(!isLoaded)
            NLSection(footer: String(localized: "files.clear_why", defaultValue: "Your PCs stay paired, and received files stay where they are.")) {
                NLRow(String(localized: "files.clear", defaultValue: "Clear all history"), icon: .delete, isDanger: true) { asksClear = true }
                    .accessibilityIdentifier("files.clear")
            }
            .disabled(!isLoaded)
        }
        .nlConfirm(
            String(localized: "files.clear_ask", defaultValue: "Clear all history?"),
            message: String(localized: "files.clear_what", defaultValue: "The clipboard history, the Timeline and the chats on this iPhone are deleted."),
            button: String(localized: "history.clear", defaultValue: "Clear"),
            isPresented: $asksClear
        ) {
            Task {
                if await model.perform({ try $0.clearAllLocalData() }) != nil {
                    message = NLMessage(String(localized: "files.cleared", defaultValue: "History cleared"))
                }
            }
        }
        .nlToast($message)
        .task {
            let found = try? await model.attempt { node in (node.clipboardHistoryEnabled(), try node.timelineRetention()) }
            guard let (isOn, retention) = found else { return }
            keepsClips = isOn
            days = retention.maxDays
            isLoaded = true
        }
    }

    private static func name(_ days: UInt32) -> String {
        Duration.seconds(Double(days) * 86_400).formatted(.units(allowed: [.days], width: .wide))
    }

    private func run(_ work: @escaping @Sendable (NectarlinkNode) throws -> Void) {
        Task { await model.perform { try work($0) } }
    }

    private func openFiles() {
        let folder = URL.documentsDirectory.appending(path: "Received", directoryHint: .isDirectory)
        // Opens the Files app at our folder.
        if let url = URL(string: folder.absoluteString.replacing("file://", with: "shareddocuments://", maxReplacements: 1)) { openURL(url) }
    }
}
