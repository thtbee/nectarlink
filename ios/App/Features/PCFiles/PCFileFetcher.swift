// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation

/// Gets files from a PC's folders: one at a time to look at, as a copy that goes again when
/// it's closed, and any number to keep, in Received.
@MainActor
@Observable
final class PCFileFetcher {
    static let shared = PCFileFetcher(
        copies: URL.temporaryDirectory.appending(path: folderName, directoryHint: .isDirectory), kept: ReceivedStore.folder
    )

    /// Where the copies to look at are, each in a folder of its own.
    nonisolated static let folderName = "PCFilesOpen"

    /// The one that's being opened.
    struct Opening: Equatable, Sendable {
        var pc: String
        var item: PCFolder.Item
        /// The core's name for it. Nothing until the PC has begun.
        var transfer: String?
    }

    private(set) var opening: Opening?
    /// It's here: the page shows it in Apple's viewer.
    private(set) var opened: URL?
    /// Why the last one couldn't be opened or kept.
    var problem: String?
    /// What's being kept or was, by PC and path, with the core's name for it.
    private(set) var kept: [String: String] = [:]
    /// Asked for a moment ago: a second tap wouldn't fetch it twice.
    private(set) var asked: Set<String> = []

    @ObservationIgnored private let copies: URL
    @ObservationIgnored private let keptFolder: URL
    @ObservationIgnored private var work: Task<Void, Never>?

    init(copies: URL, kept: URL) {
        self.copies = copies
        keptFolder = kept
        // Left behind when iOS ended the app while one was open.
        try? FileManager.default.removeItem(at: copies)
    }

    /// Whether files the core saved are only here to be looked at, not received to be kept.
    nonisolated static func isOnlyToLookAt(_ saved: [String]) -> Bool {
        !saved.isEmpty && saved.allSatisfy { $0.split(separator: "/").contains(Substring(folderName)) }
    }

    /// Fetches a copy and shows it. Another one that was on its way is given up.
    func open(_ item: PCFolder.Item, on pc: String, _ model: AppModel) {
        cancelOpening()
        close()
        problem = nil
        opening = Opening(pc: pc, item: item)
        let folder = copies.appending(path: UUID().uuidString, directoryHint: .isDirectory)
        work = Task {
            var transfer: String?
            do {
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let path = item.path, place = folder.path(percentEncoded: false)
                // Not cancelled with the page: its name is needed to stop it.
                let id = try await Task { try await model.attempt { try await $0.saveRemoteStorage(peer: pc, remotePath: path, saveDir: place) } }.value
                transfer = id
                try Task.checkCancellation()
                opening?.transfer = id
                let saved = try await Self.saved(id, model, pc: pc)
                try Task.checkCancellation()
                opening = nil
                opened = saved
            } catch {
                try? FileManager.default.removeItem(at: folder)
                if Task.isCancelled {
                    if let transfer { await model.perform(pc: pc) { $0.cancelTransfer(transferId: transfer) } }
                    return
                }
                opening = nil
                if !(error is CancellationError) { problem = Self.words(error, model, pc: pc) }
            }
        }
    }

    /// Stops the one that's on its way to be opened.
    func cancelOpening() {
        work?.cancel()
        work = nil
        opening = nil
    }

    /// It was looked at: the copy goes.
    func close() {
        guard let url = opened else { return }
        opened = nil
        try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
    }

    /// Saves it in Received. From then on it's a transfer like any other. Returns whether it began.
    @discardableResult
    func keep(_ item: PCFolder.Item, on pc: String, _ model: AppModel, center: TransferCenter) async -> Bool {
        let key = Self.key(item, on: pc)
        guard asked.insert(key).inserted else { return false }
        defer { asked.remove(key) }
        problem = nil
        do {
            let path = item.path, place = keptFolder.path(percentEncoded: false)
            let id = try await model.attempt { try await $0.saveRemoteStorage(peer: pc, remotePath: path, saveDir: place) }
            kept[key] = id
            // It was just asked for by a tap, so iOS lets a large one go on in the background.
            if item.size >= TransferCenter.largeBytes { center.keepGoing(id) }
            return true
        } catch {
            problem = Self.words(error, model, pc: pc)
            return false
        }
    }

    /// The transfer that keeps `item`, if there was one since the app started.
    func transfer(of item: PCFolder.Item, on pc: String, in model: AppModel) -> Transfer? {
        guard let id = kept[Self.key(item, on: pc)] else { return nil }
        return model.transfers.first { $0.id == id }
    }

    private static func key(_ item: PCFolder.Item, on pc: String) -> String { "\(pc)/\(item.path)" }

    struct Failed: Error { let reason: String }

    /// Waits until the core has all of it.
    private static func saved(_ id: String, _ model: AppModel, pc: String) async throws -> URL {
        var wasThere = false
        while true {
            if let transfer = model.transfers.first(where: { $0.id == id }) {
                switch transfer.status {
                case .done(let saved):
                    guard let path = saved.first else { throw Failed(reason: "other") }
                    return URL(filePath: path)
                case .failed(let reason): throw Failed(reason: reason)
                // Stopped in the list of transfers, or on the PC.
                case .cancelled: throw CancellationError()
                case .requested, .waiting, .running, .paused: wasThere = true
                }
            } else if wasThere {
                // Its PC was unpaired.
                throw CancellationError()
            }
            try await Task.sleep(for: .milliseconds(100))
        }
    }

    private static func words(_ error: any Error, _ model: AppModel, pc: String) -> String {
        if let failed = error as? Failed {
            let name = model.pc(pc)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC")
            return TransferWords.failure(failed.reason, incoming: true, pc: name)
        }
        if TransferWords.isFull(error) { return String(localized: "transfer.failed_full_here", defaultValue: "Not enough space on this iPhone.") }
        return model.message(for: error, pc: pc)
    }
}
