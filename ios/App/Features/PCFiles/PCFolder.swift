// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation
import UniformTypeIdentifiers

/// One of a PC's shared folders, as the PC lists it. The iPhone may look and download, and
/// change nothing there.
@MainActor
@Observable
final class PCFolder {
    /// A file or folder on the PC. `path` is how the PC knows it, from its shared folders on.
    struct Item: Identifiable, Hashable, Sendable {
        var path: String
        var name: String
        var isFolder: Bool
        var size: Int64
        var modified: Date?

        var id: String { path }

        var type: UTType? {
            isFolder ? .folder : UTType(filenameExtension: (name as NSString).pathExtension)
        }
    }

    enum Trouble: Equatable, Sendable {
        /// The PC doesn't share its folders with this iPhone.
        case notShared
        case offline
        case tooOld
        /// Moved or deleted on the PC.
        case gone
        case other
    }

    let pc: String
    let path: String
    /// Nothing before the PC answered once.
    private(set) var items: [Item]?
    private(set) var trouble: Trouble?
    private(set) var isLoading = false
    @ObservationIgnored private var round = 0

    init(pc: String, path: String) {
        self.pc = pc
        self.path = path
    }

    /// Asks the PC what's in it now. What was there stays on screen meanwhile.
    func load(_ model: AppModel) async {
        round += 1
        let round = round, pc = pc, path = path
        isLoading = true
        do {
            let found = try await model.attempt { try $0.listRemoteStorage(peer: pc, path: path) }
            guard round == self.round else { return }
            items = Self.items(found, in: path)
            trouble = nil
        } catch {
            guard round == self.round else { return }
            // The page went away while it waited: that's no trouble of the PC's.
            if !(error is CancellationError) { trouble = Self.trouble(for: error) }
        }
        isLoading = false
    }

    /// The files and folders whose names have `words` in them.
    func shown(_ words: String) -> [Item] {
        let items = items ?? []
        return words.isEmpty ? items : items.filter { $0.name.localizedStandardContains(words) }
    }

    /// Folders first, then by name, as people count: "Page 2" before "Page 10".
    nonisolated static func items(_ found: [RemoteStorageEntry], in folder: String) -> [Item] {
        var seen: Set<String> = []
        return found.compactMap { entry -> Item? in
            guard !entry.name.isEmpty else { return nil }
            let path = entry.path.isEmpty ? (folder.isEmpty ? entry.name : "\(folder)/\(entry.name)") : entry.path
            // A list needs each of them once, whatever a PC sends.
            guard seen.insert(path).inserted else { return nil }
            return Item(
                path: path, name: entry.name, isFolder: entry.kind == "dir", size: Int64(clamping: entry.size),
                modified: entry.modified > 0 ? Date(timeIntervalSince1970: Double(entry.modified) / 1000) : nil
            )
        }
        .sorted { a, b in
            if a.isFolder != b.isFolder { return a.isFolder }
            let order = a.name.localizedStandardCompare(b.name)
            return order == .orderedSame ? a.path < b.path : order == .orderedAscending
        }
    }

    nonisolated static func trouble(for error: any Error) -> Trouble {
        switch error {
        case NectarlinkError.Denied: .notShared
        case NectarlinkError.Offline, NectarlinkError.NotPaired, NectarlinkError.Timeout, NectarlinkError.Network: .offline
        case NectarlinkError.Unsupported, NectarlinkError.VersionTooOld: .tooOld
        case NectarlinkError.NotFound: .gone
        default: .other
        }
    }
}
