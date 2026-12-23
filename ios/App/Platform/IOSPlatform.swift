// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkCore
import NectarlinkShared

/// What the core asks of the iPhone. Whatever isn't here answers "can't", from the defaults
/// in `Packages/NectarlinkCore`.
///
/// The calls come on the core's own threads. They may take a moment there, but never wait
/// for the main thread's work, except the unlock ones, which wait for the owner.
final class IOSPlatform: Platform {
    /// Where a call goes that ends on a screen.
    struct Screens: Sendable {
        var ring: @MainActor @Sendable (Bool) -> Void
        /// Shows a link from a PC, by its ID.
        var link: @MainActor @Sendable (String, URL) -> Void
        var task: @MainActor @Sendable (String, TaskNotify) -> Void
    }

    private let screens: Screens
    private let pasteboard = Pasteboard()
    private let unlock: UnlockKeys
    /// Opens a file the send queue kept by name. The core closes the descriptor.
    private let openFile: @Sendable (String) -> Int32?
    private let facts: @Sendable () -> ReportDevice?

    init(
        screens: Screens,
        unlock: UnlockKeys,
        openFile: @escaping @Sendable (String) -> Int32?,
        facts: @escaping @Sendable () -> ReportDevice?
    ) {
        self.screens = screens
        self.unlock = unlock
        self.openFile = openFile
        self.facts = facts
    }

    // MARK: Find my iPhone

    func startRinging() {
        Task { @MainActor in screens.ring(true) }
    }

    func stopRinging() {
        Task { @MainActor in screens.ring(false) }
    }

    // MARK: Clipboard

    func setClipboard(text: String) -> Bool { pasteboard.write(text) }

    func setClipboardRich(text: String, html: String?, rtf: String?) -> Bool {
        pasteboard.write(text, html: html, rtf: rtf)
    }

    func setClipboardPrivate(text: String) -> Bool { pasteboard.writePrivate(text) }

    func clearClipboardPrivate(text: String) { pasteboard.clearPrivate() }

    func setClipboardImage(mime: String, bytes: Data) -> Bool { pasteboard.writeImage(bytes, mime: mime) }

    // MARK: From a PC

    func openLink(fromId: String, url: String) -> Bool {
        guard let link = URL(string: url), let scheme = link.scheme?.lowercased(), ["http", "https"].contains(scheme) else { return false }
        Task { @MainActor in screens.link(fromId, link) }
        return true
    }

    func taskNotify(fromId: String, task: TaskNotify) -> Bool {
        Task { @MainActor in screens.task(fromId, task) }
        return true
    }

    func openUri(uri: String) -> Int32? { openFile(uri) }

    func diagFacts() -> ReportDevice? { facts() }

    // MARK: Unlocking PCs

    func unlockWrap(pc: String, pcName: String, userName: String, user: String, key: Data) throws -> Data {
        try unlock.wrap(pc: pc, pcName: pcName, account: user, accountName: userName, secret: key)
    }

    func unlockUnwrap(pc: String, pcName: String, userName: String, user: String, wrapped: Data) throws -> Data {
        try unlock.unwrap(pc: pc, pcName: pcName, account: user, accountName: userName, wrapped: wrapped)
    }

    func unlockForget(pc: String, user: String?) {
        unlock.forget(.windows, pc: pc, account: user)
    }

    func linuxUnlockEnroll(
        pc: String, pcName: String, userName: String, uid: UInt32, timeoutMs: UInt64, attempt: LinuxUnlockAttempt
    ) throws -> Data {
        try unlock.enrollLinux(
            pc: pc, pcName: pcName, uid: uid, accountName: userName,
            within: .milliseconds(Int64(clamping: timeoutMs)), isCancelled: { attempt.isCancelled() }
        )
    }

    func linuxUnlockSign(pc: String, uid: UInt32, transcript: Data, attempt: LinuxUnlockAttempt) throws -> Data {
        try unlock.signLinux(pc: pc, uid: uid, transcript: transcript, isCancelled: { attempt.isCancelled() })
    }

    func linuxUnlockForget(pc: String, uid: UInt32?) {
        unlock.forget(.linux, pc: pc, account: uid.map(String.init))
    }
}

/// The capabilities an iPhone has beyond those every device has. The core adds nothing to them.
enum IOSCapabilities {
    static func now(canUnlock: Bool) -> [String] {
        // Takes a PC's clipboard; sends its own at a tap.
        var ids = [CapabilityID.clipWrite, CapabilityID.clipShare]
        if canUnlock { ids += [CapabilityID.unlockKey, CapabilityID.unlockLinuxKey] }
        return ids
    }
}
