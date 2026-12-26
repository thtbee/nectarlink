// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Darwin
import Foundation
import NectarlinkCore
import Synchronization

/// Tells the PCs when something changes in a folder they look at (`storage.changed`), so
/// what they show is never old. Only while NectarLink runs.
final class FolderWatch: Sendable {
    /// More than a PC has open at once. The one looked at longest ago goes first.
    private static let limit = 24

    private struct Watched {
        var path: String
        var source: any DispatchSourceFileSystemObject
    }

    private struct State {
        var watched: [Watched] = []
        var node: NectarlinkNode?
    }

    private let state = Mutex(State())
    private let queue = DispatchQueue(label: "app.nectarlink.folders")
    private let folders: SharedFolders

    init(folders: SharedFolders = .shared) {
        self.folders = folders
    }

    func start(_ node: NectarlinkNode) {
        state.withLock { $0.node = node }
        folders.watch { [weak self] path, url in self?.look(at: url, path) }
    }

    func stop() {
        folders.watch(nil)
        let gone = state.withLock { state in
            defer { state = State() }
            return state.watched
        }
        gone.forEach { $0.source.cancel() }
    }

    /// Called while iOS lets the app into the folder. The open descriptor stays good after that.
    private func look(at url: URL, _ path: String) {
        let isKnown = state.withLock { state in
            guard let index = state.watched.firstIndex(where: { $0.path == path }) else { return false }
            state.watched.append(state.watched.remove(at: index))
            return true
        }
        guard !isKnown else { return }
        let descriptor = open(url.path, O_EVTONLY)
        guard descriptor >= 0 else { return }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: [.write, .rename, .delete], queue: queue)
        source.setEventHandler { @Sendable [weak self] in self?.changed(path) }
        source.setCancelHandler { @Sendable in close(descriptor) }
        source.activate()
        let old = state.withLock { state -> Watched? in
            state.watched.append(Watched(path: path, source: source))
            return state.watched.count > Self.limit ? state.watched.removeFirst() : nil
        }
        old?.source.cancel()
    }

    private func changed(_ path: String) {
        guard let node = state.withLock({ $0.node }) else { return }
        Task { await node.storageChanged(path: path) }
    }
}
