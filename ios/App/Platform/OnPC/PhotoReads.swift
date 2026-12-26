// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization

/// The videos (or photos) a PC reads in parts while it plays them (docs/protocol/photos.md
/// §2.8). It asks for each MB by itself and for two at once, so finding the file is done once
/// and kept until a while after the last read. Blocks: it's called on the core's threads.
final class PhotoReads: Sendable {
    /// A file that can be opened as often as needed while this is kept.
    struct File: Sendable {
        var name: String
        var path: String
        /// What lets this app read a file of Photos' own.
        var access: (any Sendable)?
        /// Made for these reads: it goes with them.
        var copy: URL?
    }

    /// When a photo changes, it's another file.
    struct Version: Equatable, Sendable {
        var changed: Date?
    }

    /// How long what nobody reads stays: one that's still on its way from iCloud, one in Photos,
    /// and a copy, which may have taken long to get.
    struct Stay: Sendable {
        var fetching = Duration.seconds(3)
        var found = Duration.seconds(60)
        var copy = Duration.seconds(10 * 60)
    }

    /// Ends getting a file that no PC waits for any more.
    final class Stop: Sendable {
        private let state = Mutex<(isStopped: Bool, action: (@Sendable () -> Void)?)>((false, nil))

        var isStopped: Bool { state.withLock { $0.isStopped } }

        /// `action` is called once, right now when it's too late already.
        func then(_ action: @escaping @Sendable () -> Void) {
            let isLate = state.withLock { state in
                if !state.isStopped { state.action = action }
                return state.isStopped
            }
            if isLate { action() }
        }

        func stop() {
            let action = state.withLock { state in
                defer { state = (true, nil) }
                return state.action
            }
            action?()
        }
    }

    /// The most videos kept at once.
    private static let most = 4

    /// A file, or the wait for it.
    private final class Item: Sendable {
        let version: Version
        let stop = Stop()
        private let result = Mutex<Result<File, any Error>?>(nil)
        private let ready = DispatchGroup()

        init(_ version: Version) {
            self.version = version
            ready.enter()
        }

        var file: File? { try? result.withLock { $0 }?.get() }

        func finish(_ found: Result<File, any Error>) {
            result.withLock { $0 = found }
            ready.leave()
        }

        func wait() throws -> File {
            ready.wait()
            guard let result = result.withLock({ $0 }) else { throw ReadFailure.Failed(reason: "it isn't ready") }
            return try result.get()
        }

        /// What still reads a copy reads on: its file is open.
        func letGo() {
            stop.stop()
            if let copy = file?.copy { try? FileManager.default.removeItem(at: copy) }
        }
    }

    private struct State {
        var items: [String: Item] = [:]
        /// How many read each. Below zero, that many ended before their `open` got here.
        var readers: [String: Int] = [:]
        /// The latest read of each, by its number, so one that's read again meanwhile stays.
        var latest: [String: Int] = [:]
        var reads = 0
        /// The least recently read first.
        var order: [String] = []

        mutating func take(_ id: String) -> Item? {
            order.removeAll { $0 == id }
            return items.removeValue(forKey: id)
        }
    }

    private let state = Mutex(State())
    private let stay: Stay
    private let version: @Sendable (String) -> Version?
    private let find: @Sendable (String, Stop) throws -> File

    /// - Parameters:
    ///   - version: Nil when there's no such photo for this app, any more.
    ///   - find: Gets the file, for as long as it takes.
    init(stay: Stay = Stay(), version: @escaping @Sendable (String) -> Version?, find: @escaping @Sendable (String, Stop) throws -> File) {
        self.stay = stay
        self.version = version
        self.find = find
    }

    /// The file of `id` for one read, or nil when it's gone. Each call has one of `over`, mostly
    /// after it. That comes from another thread, so a PC that gives up at once can also be first:
    /// then nothing is opened, as nobody would let go of it.
    func open(_ id: String, isAllowed: Bool) throws -> FileToSend? {
        let isOver = state.withLock { state in
            let readers = state.readers[id, default: 0]
            state.readers[id] = readers == -1 ? nil : readers + 1
            guard readers >= 0 else { return true }
            state.reads += 1
            state.latest[id] = state.reads
            return false
        }
        if isOver { throw CancellationError() }
        guard isAllowed, let version = version(id) else {
            let gone = state.withLock { $0.take(id) }
            gone?.letGo()
            return nil
        }
        let (item, isNew, old) = state.withLock { state -> (Item, Bool, [Item]) in
            state.order.removeAll { $0 == id }
            state.order.append(id)
            if let item = state.items[id], item.version == version { return (item, false, []) }
            var old = [state.items[id]].compactMap(\.self)
            let item = Item(version)
            state.items[id] = item
            while state.items.count > Self.most, let idle = state.order.first(where: { state.readers[$0, default: 0] == 0 }) {
                if let item = state.take(idle) { old.append(item) }
            }
            return (item, true, old)
        }
        for old in old { old.letGo() }
        if isNew {
            let found = Result { try find(id, item.stop) }
            item.finish(found)
            // Given up in the very moment it came.
            if item.stop.isStopped { item.letGo() }
            // The next read tries again.
            if case .failure = found { state.withLock { if $0.items[id] === item { _ = $0.take(id) } } }
        }
        let file = try item.wait()
        return .path(name: file.name, path: file.path, folder: nil)
    }

    /// A read ended, or the PC doesn't wait for it any more.
    func over(_ id: String) {
        let left = state.withLock { state -> (read: Int?, stay: Duration)? in
            let readers = state.readers[id, default: 0]
            state.readers[id] = readers == 1 ? nil : readers - 1
            guard readers == 1 else { return nil }
            let read = state.latest.removeValue(forKey: id)
            guard let item = state.items[id] else { return nil }
            state.latest[id] = read
            let file = item.file
            return (read, file == nil ? stay.fetching : file?.copy == nil ? stay.found : stay.copy)
        }
        guard let left else { return }
        Task.detached(priority: .utility) { [weak self] in
            try? await Task.sleep(for: left.stay)
            self?.leave(id, after: left.read)
        }
    }

    /// Lets go of `id` unless it was read again after that one read.
    private func leave(_ id: String, after read: Int?) {
        let item = state.withLock { state -> Item? in
            guard state.readers[id] == nil, state.latest[id] == read else { return nil }
            state.latest[id] = nil
            return state.take(id)
        }
        item?.letGo()
    }
}
