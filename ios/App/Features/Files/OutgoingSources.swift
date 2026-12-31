// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import NectarlinkShared
import Synchronization
import os

/// Where the bytes are that the core sends.
///
/// The core keeps a waiting send for up to two weeks and opens its files when their turn
/// comes. iOS gives the app a new folder with every update, so a path wouldn't last that
/// long. Instead the core gets an address of ours, `nectarlink-out:<batch>/<n>`, and asks
/// here for the open file.
///
/// Everything sent together is a batch, a folder in `Outgoing/`:
///
/// ```text
/// Outgoing/<batch>/batch.json     what it is and where its files are
///                 /items/<n>      files that had to be made or moved here: photos, scans,
///                                 what an extension left
/// ```
///
/// A file picked in Files stays where it is: the batch keeps a bookmark, and nothing is copied.
final class OutgoingSources: Sendable {
    /// Where one file of a batch is.
    enum Place: Codable, Equatable, Sendable {
        /// In the batch's own folder.
        case own(String)
        /// Somewhere else on the iPhone or in iCloud Drive: one of the batch's bookmarks, and
        /// the way from there when a whole folder was picked.
        case picked(bookmark: Int, path: String?)
    }

    struct Item: Codable, Equatable, Sendable {
        var name: String
        /// The folder it's in on the other side: `Trip/Day 1`.
        var folder: String?
        var size: Int64
        var place: Place
    }

    /// Something shared along with the files that isn't one.
    enum Words: Codable, Equatable, Sendable {
        case text(String)
        case link(String)
    }

    struct Batch: Codable, Equatable, Sendable {
        var version = 1
        var id: UUID
        /// The PC it's for.
        var pc: String
        var created: Date
        var bookmarks: [Data] = []
        var items: [Item] = []
        /// Texts and links that still have to go.
        var words: [Words] = []
        /// The core's transfer, once it has taken the batch.
        var transfer: String?
        /// Another app handed it over, so the PC leaves its clipboard alone.
        var fromApp = false
        /// The share sheet began to send it. What's left goes under the names it used, one for
        /// each of `words`, so nothing arrives twice.
        var begun: [String]?

        init(id: UUID, pc: String, created: Date) {
            self.id = id
            self.pc = pc
            self.created = created
        }

        /// What an extension left. Its files are in the batch's folder by now.
        /// Without what the PC has already: `through` are places in the manifest.
        init(_ manifest: OutboxManifest, through: Set<Int> = [], wasBegun: Bool = false) {
            self.init(id: manifest.id, pc: manifest.pc ?? "", created: Date(timeIntervalSince1970: Double(manifest.createdMs) / 1000))
            fromApp = true
            var names: [String] = []
            for (number, item) in manifest.items.enumerated() where !through.contains(number) {
                switch item.kind {
                case .file:
                    guard let file = item.file else { continue }
                    items.append(.init(name: item.name, folder: item.folder, size: item.size, place: .own(file)))
                case .text: words.append(.text(item.text ?? ""))
                case .link: words.append(.link(item.text ?? ""))
                }
                if wasBegun, item.kind != .file { names.append(DirectSend.name(of: number, in: manifest.id)) }
            }
            if wasBegun { begun = names }
        }

        var bytes: Int64 { items.reduce(0) { $0 + $1.size } }

        /// The first of `words` is through.
        mutating func wordWent() {
            words.removeFirst()
            if begun?.isEmpty == false { begun?.removeFirst() }
        }
    }

    static let scheme = "nectarlink-out"
    static let shared = OutgoingSources(
        root: URL.applicationSupportDirectory.appending(path: "NectarLink/Outgoing", directoryHint: .isDirectory)
    )

    private struct State {
        var batches: [UUID: Batch] = [:]
        /// Bookmarks that were resolved in this run, so a folder of thousands isn't looked up each time.
        var resolved: [UUID: [Int: URL]] = [:]
    }

    let root: URL
    private let state = Mutex(State())
    private static let log = Logger(subsystem: "app.nectarlink", category: "outgoing")

    init(root: URL) {
        self.root = root
    }

    // MARK: Batches

    func folder(_ id: UUID) -> URL {
        root.appending(path: id.uuidString, directoryHint: .isDirectory)
    }

    /// Makes the batch's folder, with room for its own files.
    func prepareFolder(_ id: UUID) throws {
        try FileManager.default.createDirectory(
            at: folder(id).appending(path: "items", directoryHint: .isDirectory),
            withIntermediateDirectories: true,
            attributes: [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        )
        var root = root
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? root.setResourceValues(values)
    }

    func save(_ batch: Batch) throws {
        try prepareFolder(batch.id)
        try JSONEncoder().encode(batch).write(
            to: folder(batch.id).appending(path: "batch.json"),
            options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
        )
        state.withLock { state in
            if state.batches[batch.id]?.bookmarks != batch.bookmarks { state.resolved[batch.id] = nil }
            state.batches[batch.id] = batch
        }
    }

    func batch(_ id: UUID) -> Batch? { try? read(id) }

    /// Nil when it never became a batch. Throws while that can't be told.
    private func read(_ id: UUID) throws(KeptFileUnreadable) -> Batch? {
        if let known = state.withLock({ $0.batches[id] }) { return known }
        let data: Data
        do {
            data = try Data(contentsOf: folder(id).appending(path: "batch.json"))
        } catch {
            if FileTrouble.isNoFile(error) { return nil }
            throw KeptFileUnreadable()
        }
        guard let batch = try? JSONDecoder().decode(Batch.self, from: data), batch.id == id else { return nil }
        state.withLock { $0.batches[id] = batch }
        return batch
    }

    /// The core took it: from here on the batch lives as long as that transfer does.
    func note(transfer: String, for id: UUID) throws {
        guard var batch = batch(id) else { return }
        batch.transfer = transfer
        try save(batch)
    }

    func remove(_ id: UUID) {
        state.withLock {
            $0.batches[id] = nil
            $0.resolved[id] = nil
        }
        try? FileManager.default.removeItem(at: folder(id))
    }

    /// Every batch on disk, oldest first.
    func all() -> [Batch] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
        return names.compactMap { UUID(uuidString: $0) }.compactMap(batch).sorted { $0.created < $1.created }
    }

    /// The batch a transfer sends from.
    func batch(ofTransfer id: String) -> Batch? {
        all().first { $0.transfer == id }
    }

    /// Deletes the batches whose transfer the core no longer has, and folders that never
    /// became a batch because the app was stopped while it made them. `active` are the IDs in
    /// the core's queue. Batches the core never took are returned: they still have to go.
    func sweep(active: Set<String>, keeping busy: Set<UUID> = []) -> [Batch] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? []
        var untaken: [Batch] = []
        for id in names.compactMap({ UUID(uuidString: $0) }) where !busy.contains(id) {
            let found: Batch?
            do { found = try read(id) } catch { continue }
            guard let batch = found else {
                switch Outbox.manifest(in: folder(id), id: id) {
                case .success(let manifest):
                    // Taken from an extension, and the app was stopped before it was a batch.
                    let place = folder(id)
                    let batch = Batch(manifest, through: Outbox.through(in: place), wasBegun: Outbox.wasBegun(in: place))
                    if (try? save(batch)) != nil { untaken.append(batch) }
                case .failure(.unreadable): break
                case .failure: remove(id)
                }
                continue
            }
            if let transfer = batch.transfer, batch.words.isEmpty {
                if !active.contains(transfer) { remove(id) }
            } else {
                untaken.append(batch)
            }
        }
        return untaken.sorted { $0.created < $1.created }
    }

    // MARK: For the core

    /// The batch's files as the core takes them.
    static func files(of batch: Batch) -> [FileToSend] {
        batch.items.indices.map { index in
            .uri(name: batch.items[index].name, uri: address(batch.id, index), folder: batch.items[index].folder)
        }
    }

    static func address(_ batch: UUID, _ index: Int) -> String {
        "\(scheme):\(batch.uuidString)/\(index)"
    }

    static func parse(_ address: String) -> (batch: UUID, index: Int)? {
        guard address.hasPrefix(scheme + ":") else { return nil }
        let parts = address.dropFirst(scheme.count + 1).split(separator: "/", omittingEmptySubsequences: false)
        guard parts.count == 2, let batch = UUID(uuidString: String(parts[0])), let index = Int(parts[1]), index >= 0 else { return nil }
        return (batch, index)
    }

    /// Opens the file at `address` for reading and hands over its descriptor, which the
    /// caller closes. Blocks, for as long as iCloud takes when the file isn't on the iPhone:
    /// never on the main thread. None when it's gone. `waiting` gets a way to end the wait.
    func open(_ address: String, waiting: ((FetchCancel) -> Void)? = nil) -> Int32? {
        guard let (id, index) = Self.parse(address), let batch = batch(id), batch.items.indices.contains(index) else { return nil }
        switch batch.items[index].place {
        case .own(let path):
            return Self.descriptor(folder(id).appending(path: path))
        case .picked(let bookmark, let path):
            guard let root = resolve(bookmark, of: batch) else { return nil }
            return Self.withAccess(to: root) {
                let file = path.map { root.appending(path: $0) } ?? root
                return try? Self.coordinated(file, cancel: waiting) { Self.descriptor($0) }
            } ?? nil
        }
    }

    private func resolve(_ index: Int, of batch: Batch) -> URL? {
        if let known = state.withLock({ $0.resolved[batch.id]?[index] }) { return known }
        guard batch.bookmarks.indices.contains(index) else { return nil }
        var stale = false
        guard let url = try? URL(resolvingBookmarkData: batch.bookmarks[index], options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else {
            Self.log.notice("a picked file can't be found any more")
            return nil
        }
        state.withLock { $0.resolved[batch.id, default: [:]][index] = url }
        if stale, let fresh = Self.withAccess(to: url, { try? Self.bookmark(url) }) {
            // Moved or renamed since: keep the new place.
            var batch = batch
            batch.bookmarks[index] = fresh
            try? save(batch)
        }
        return url
    }

    // MARK: Reaching files outside the app

    static func bookmark(_ url: URL) throws -> Data {
        try url.bookmarkData(options: [], includingResourceValuesForKeys: nil, relativeTo: nil)
    }

    /// iOS lets the app at a picked file only between these two calls, and counts them. An
    /// open descriptor stays good afterwards.
    static func withAccess<T>(to url: URL, _ body: () throws -> T) rethrows -> T {
        let granted = url.startAccessingSecurityScopedResource()
        defer { if granted { url.stopAccessingSecurityScopedResource() } }
        return try body()
    }

    /// Reads through the file's provider: iCloud Drive and the like fetch it first. `cancel`
    /// gets a way to stop waiting for that.
    static func coordinated<T>(_ url: URL, cancel: ((FetchCancel) -> Void)? = nil, _ read: (URL) throws -> T) throws -> T {
        let coordinator = NSFileCoordinator()
        cancel?(FetchCancel(coordinator: coordinator))
        var failed: NSError?
        var result: Result<T, any Error>?
        coordinator.coordinate(readingItemAt: url, options: [.withoutChanges], error: &failed) { place in
            result = Result { try read(place) }
        }
        if let failed { throw failed }
        guard let result else { throw CancellationError() }
        return try result.get()
    }

    private static func descriptor(_ url: URL) -> Int32? {
        let descriptor = Darwin.open(url.path, O_RDONLY | O_CLOEXEC)
        return descriptor >= 0 ? descriptor : nil
    }
}

/// Stops waiting for a file that iCloud Drive or another provider fetches.
///
/// Unchecked, because a coordinator isn't for several threads, but its `cancel` is: "You can
/// call this method from any thread" (NSFileCoordinator.h). Nothing else of it can be reached.
struct FetchCancel: @unchecked Sendable {
    fileprivate let coordinator: NSFileCoordinator

    func callAsFunction() {
        coordinator.cancel()
    }
}
