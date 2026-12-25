// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import Foundation
import NectarlinkShared
import UniformTypeIdentifiers

// These are in the app and in the widget extension: a Control names the intent it runs. The
// core is only in the app. On iOS 27 `allowedExecutionTargets` says so; before, iOS runs a
// `LiveActivityIntent` in the app's process, which is the reason for that protocol here.

struct LockPC: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.lock", defaultValue: "Lock PC")
    static let description = IntentDescription(LocalizedStringResource("intent.lock_about", defaultValue: "Locks your PC's screen."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}
    init(pc: PCEntity?) { self.pc = pc }

    static var parameterSummary: some ParameterSummary { Summary("Lock \(\.$pc)") }

    func perform() async throws -> some IntentResult {
        try await PCActionDesk.perform(.lock, on: pc?.id)
        return .result()
    }
}

struct WakePC: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.wake", defaultValue: "Wake PC")
    static let description = IntentDescription(LocalizedStringResource("intent.wake_about", defaultValue: "Wakes your PC when it's asleep or off. Your iPhone has to be on the same network."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}
    init(pc: PCEntity?) { self.pc = pc }

    static var parameterSummary: some ParameterSummary { Summary("Wake \(\.$pc)") }

    func perform() async throws -> some IntentResult {
        try await PCActionDesk.perform(.wake, on: pc?.id)
        return .result()
    }
}

struct RingPC: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.ring", defaultValue: "Ring PC")
    static let description = IntentDescription(LocalizedStringResource("intent.ring_about", defaultValue: "Makes your PC ring so you can find it. Again to stop it."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .alwaysAllowed
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}
    init(pc: PCEntity?) { self.pc = pc }

    static var parameterSummary: some ParameterSummary { Summary("Ring \(\.$pc)") }

    func perform() async throws -> some IntentResult {
        try await PCActionDesk.perform(.ring, on: pc?.id)
        return .result()
    }
}

struct PressDeckTile: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.press", defaultValue: "Press Deck tile")
    static let description = IntentDescription(LocalizedStringResource("intent.press_about", defaultValue: "Does what a tile of your Deck does on your PC."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.tile", defaultValue: "Deck tile"))
    var tile: DeckTileEntity?

    init() {}
    init(tile: DeckTileEntity?) { self.tile = tile }

    static var parameterSummary: some ParameterSummary { Summary("Press \(\.$tile)") }

    func perform() async throws -> some IntentResult {
        guard let tile, let parts = DeckTileEntity.parts(of: tile.id) else { throw PCActionError.noTile }
        try await PCActionDesk.perform(.tile(parts.tile), on: parts.pc)
        return .result()
    }
}

/// Opens the app: iOS lets nobody read the clipboard in the background.
struct SendClipboard: AppIntent {
    static let title = LocalizedStringResource("intent.clipboard", defaultValue: "Send clipboard")
    static let description = IntentDescription(LocalizedStringResource("intent.clipboard_about", defaultValue: "Opens NectarLink and puts what you copied on your PC's clipboard."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .foreground(.immediate)
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}
    init(pc: PCEntity?) { self.pc = pc }

    static var parameterSummary: some ParameterSummary { Summary("Send clipboard to \(\.$pc)") }

    func perform() async throws -> some IntentResult {
        try await PCActionDesk.perform(.clipboard, on: pc?.id)
        return .result()
    }
}

struct SendText: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.text", defaultValue: "Send text to PC")
    static let description = IntentDescription(LocalizedStringResource("intent.text_about", defaultValue: "Puts a text on your PC's clipboard."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.text_parameter", defaultValue: "Text"), inputOptions: String.IntentInputOptions(multiline: true))
    var text: String

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}

    static var parameterSummary: some ParameterSummary { Summary("Send \(\.$text) to \(\.$pc)") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let result = try await PCActionDesk.perform(.text(text), on: pc?.id)
        return .result(dialog: IntentDialog(result.said))
    }
}

struct OpenLinkOnPC: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.link", defaultValue: "Open link on PC")
    static let description = IntentDescription(LocalizedStringResource("intent.link_about", defaultValue: "Opens a web page in your PC's browser."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.link_parameter", defaultValue: "Link"))
    var link: URL

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}

    static var parameterSummary: some ParameterSummary { Summary("Open \(\.$link) on \(\.$pc)") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        guard let scheme = link.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            throw PCActionError(String(localized: "intent.link_only_web", defaultValue: "Only web pages can be opened on your PC."))
        }
        let result = try await PCActionDesk.perform(.link(link), on: pc?.id)
        return .result(dialog: IntentDialog(result.said))
    }
}

/// Also what the ready-made "Send to PC" shortcut in the share sheet runs.
struct SendFilesToPC: LiveActivityIntent {
    static let title = LocalizedStringResource("intent.files", defaultValue: "Send files to PC")
    static let description = IntentDescription(LocalizedStringResource("intent.files_about", defaultValue: "Sends files and photos to your PC. If it isn't on, they go when it's back and you open NectarLink."))
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication
    static let supportedModes: IntentModes = .background
    @available(iOS 27, *) static var allowedExecutionTargets: IntentExecutionTargets { .main }

    @Parameter(title: LocalizedStringResource("intent.files_parameter", defaultValue: "Files"), supportedContentTypes: [.item])
    var files: [IntentFile]

    @Parameter(title: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    var pc: PCEntity?

    init() {}

    static var parameterSummary: some ParameterSummary { Summary("Send \(\.$files) to \(\.$pc)") }

    func perform() async throws -> some IntentResult & ProvidesDialog {
        let ready = try Self.gather(files)
        let action = PCAction.files(ready.map(\.url), names: ready.map(\.name))
        let result: PCActionResult
        if #available(iOS 27, *) {
            result = try await sendWithoutHurry(action)
        } else {
            result = try await PCActionDesk.perform(action, on: pc?.id)
        }
        return .result(dialog: IntentDialog(result.said))
    }

    /// Puts the files in a place of our own: Shortcuts' own are gone when this ends. A copy
    /// on the same storage takes no space, and nothing is read into memory.
    static func gather(_ files: [IntentFile]) throws -> [(url: URL, name: String)] {
        guard !files.isEmpty else {
            throw PCActionError(String(localized: "intent.no_files", defaultValue: "There's nothing to send."))
        }
        let folder = FileManager.default.temporaryDirectory.appending(path: "intent-\(UUID().uuidString)", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        do {
            return try files.enumerated().map { number, file in
                let place = folder.appending(path: String(number))
                if let url = file.fileURL {
                    let granted = url.startAccessingSecurityScopedResource()
                    defer { if granted { url.stopAccessingSecurityScopedResource() } }
                    try FileManager.default.copyItem(at: url, to: place)
                } else {
                    try file.data.write(to: place)
                }
                return (place, file.filename)
            }
        } catch {
            try? FileManager.default.removeItem(at: folder)
            throw PCActionError(String(localized: "intent.files_unreadable", defaultValue: "The files couldn't be read, or your iPhone is full."))
        }
    }
}

/// On iOS 27 a large send may take longer than 30 seconds, as long as its progress moves.
@available(iOS 27, *)
extension SendFilesToPC: LongRunningIntent {
    private func sendWithoutHurry(_ action: PCAction) async throws -> PCActionResult {
        let progress = progress, pc = pc?.id
        progress.totalUnitCount = 1000
        return try await performBackgroundTask {
            try await PCActionDesk.perform(action, on: pc) { progress.completedUnitCount = Int64($0 * 1000) }
        }
    }
}

private extension PCActionResult {
    var said: LocalizedStringResource {
        switch self {
        case .done: LocalizedStringResource("intent.sent", defaultValue: "Sent.")
        case .unfinished: LocalizedStringResource("intent.unfinished", defaultValue: "Not all of it is sent yet. Open NectarLink to go on.")
        case .waiting: LocalizedStringResource("intent.waiting", defaultValue: "It's sent when your PC is back and NectarLink is open.")
        }
    }
}
