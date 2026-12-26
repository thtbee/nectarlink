// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// An extension's own connection to a PC.
public protocol DirectLine: Sendable {
    /// Sends files as the transfer `id`, and returns once the PC has them.
    func send(files: [DirectSend.File], id: String, progress: @escaping @Sendable (Double) -> Void) async throws
    func send(text: String, id: String) async throws
    func send(link: String, title: String, id: String) async throws
    /// Ends what's being sent, now. From any thread.
    func stop()
    func close() async
}

/// Sends an item of the outbox from an extension, while the app isn't there.
///
/// Whatever happens, the item is in one place afterwards: gone because the PC has all of it,
/// or back in the outbox with a note of what the PC has already.
public enum DirectSend {
    public struct File: Equatable, Sendable {
        public var place: URL
        public var name: String
        public var folder: String?

        public init(place: URL, name: String, folder: String?) {
            self.place = place
            self.name = name
            self.folder = folder
        }
    }

    public enum Outcome: Equatable, Sendable {
        case sent
        /// The app has to do the rest.
        case left
    }

    /// The name of a text or link on the way, the same whoever sends it: the PC takes it once.
    public static func name(of place: Int, in item: UUID) -> String { "\(item.uuidString)/\(place)" }

    /// The name of an item's files on the way. This beginning keeps them off the PC's clipboard:
    /// another app handed them over, they weren't copied.
    public static func transfer(of item: UUID) -> String { "app_\(item.uuidString)" }

    public static func run(
        _ claim: Outbox.Claim, over line: any DirectLine, beatEvery beat: Duration = .seconds(1), progress: @escaping @Sendable (Double) -> Void
    ) async -> Outcome {
        // Without its sign of life the app takes the item over, so it stops the moment that fails.
        let heart = Task {
            while !Task.isCancelled {
                guard claim.beat() else { return line.stop() }
                try? await Task.sleep(for: beat)
            }
        }
        let outcome: Outcome
        do {
            try await withTaskCancellationHandler {
                try await send(claim, over: line, progress: progress)
            } onCancel: {
                line.stop()
            }
            outcome = .sent
        } catch {
            outcome = .left
        }
        heart.cancel()
        await heart.value
        switch outcome {
        case .sent: claim.finish()
        case .left: claim.giveBack()
        }
        await line.close()
        return outcome
    }

    private static func send(_ claim: Outbox.Claim, over line: any DirectLine, progress: @escaping @Sendable (Double) -> Void) async throws {
        let items = Array(claim.manifest.items.enumerated())
        let files = items.filter { $0.element.kind == .file }
        if !files.isEmpty {
            let sent = files.compactMap { _, item in claim.file(item).map { File(place: $0, name: item.name, folder: item.folder) } }
            guard sent.count == files.count else { throw OutboxError.damaged }
            // The app's own transfer of this item would have the same ID, and go on where this stops.
            try await line.send(files: sent, id: transfer(of: claim.id), progress: progress)
            claim.through(Set(files.map(\.offset)))
        }
        for (place, item) in items where item.kind != .file {
            try Task.checkCancellation()
            let id = name(of: place, in: claim.id), text = item.text ?? ""
            if item.kind == .link { try await line.send(link: text, title: item.name, id: id) } else { try await line.send(text: text, id: id) }
            claim.through([place])
        }
    }
}
