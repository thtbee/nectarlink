// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Darwin
import Foundation
import NectarlinkCore
import NectarlinkShared
import Synchronization
import os

/// The folders on this iPhone a PC may open (docs/protocol/storage.md): NectarLink's own, and
/// those the user picked. Each shows as a folder at the top; an app can't reach anything else
/// on an iPhone, and nothing here lets a PC try.
///
/// The core calls it on its own threads, and only for a PC the user allowed (the `storage`
/// switch). Every path is checked twice: its words, and where it really leads.
final class SharedFolders: Sendable {
    /// One the user picked. iOS lets the app back in with the bookmark, also after a restart.
    struct Folder: Codable, Identifiable, Hashable, Sendable {
        var id: UUID
        /// As the PC shows it. No two are the same.
        var name: String
        var bookmark: Data
    }

    enum AddFailure: Error, Equatable {
        /// It's shared already, by itself or as part of another.
        case sharedAlready
        case tooMany
        case notOpened
    }

    static let shared = SharedFolders(
        own: URL.documentsDirectory, list: URL.applicationSupportDirectory.appending(path: "NectarLink/shared-folders.json")
    )

    /// What the PC calls the app's own folder, as the Files app does.
    static let ownName = "NectarLink"
    static let limit = 32
    /// Before a file's address in the core's hands.
    static let scheme = "nectarlink-folder"
    /// The PC waits half a minute for a file. One that iCloud hasn't sent by then comes the next time.
    private static let fetchLimit = DispatchTimeInterval.seconds(25)

    private let own: URL
    private let picked: KeptFile<[Folder]>
    /// Not shared any more since the app started, whether or not that could be written down.
    private let stopped = Mutex<Set<UUID>>([])
    /// Told which folder a PC looks at, and where it is, to hear when it changes.
    private let watching = Mutex<(@Sendable (String, URL) -> Void)?>(nil)
    private static let log = Logger(subsystem: "app.nectarlink", category: "folders")

    init(own: URL, list: URL) {
        self.own = own
        picked = KeptFile(list, empty: [])
    }

    func watch(_ tell: (@Sendable (String, URL) -> Void)?) {
        watching.withLock { $0 = tell }
    }

    // MARK: Which folders

    var folders: [Folder] {
        let stopped = stopped.withLock { $0 }
        return (picked.value ?? []).filter { !stopped.contains($0.id) }
    }

    /// Shares a folder the user just picked.
    @discardableResult
    func add(_ url: URL) throws -> Folder {
        let (bookmark, place) = try OutgoingSources.withAccess(to: url) { () -> (Data, String) in
            guard let place = Self.real(url.path) else { throw AddFailure.notOpened }
            do { return (try OutgoingSources.bookmark(url), place) } catch { throw AddFailure.notOpened }
        }
        // Inside of one that's shared, or around one: everything would be there twice.
        let known = [own] + folders.compactMap(url(of:))
        for other in known {
            let there = OutgoingSources.withAccess(to: other) { Self.real(other.path) }
            if let there, Self.isInside(place, there) || Self.isInside(there, place) { throw AddFailure.sharedAlready }
        }
        return try picked.change { picked in
            guard picked.count < Self.limit else { throw AddFailure.tooMany }
            let folder = Folder(id: UUID(), name: Self.freeName(url.lastPathComponent, among: picked.map(\.name) + [Self.ownName]), bookmark: bookmark)
            picked.append(folder)
            return folder
        }
    }

    /// No PC gets into it from this moment on. Throws when that couldn't be written down, on a
    /// full iPhone: then it would be shared again after a restart, and the user has to know.
    func remove(_ id: UUID) throws {
        stopped.withLock { _ = $0.insert(id) }
        try settle()
    }

    /// Writes down what's not shared any more, if that didn't work before.
    func settle() throws {
        let gone = stopped.withLock { $0 }
        try picked.change { $0.removeAll { gone.contains($0.id) } }
    }

    static func freeName(_ wanted: String, among taken: [String]) -> String {
        var clean = String(wanted.unicodeScalars.filter { $0 != "/" && $0 != "\\" && !CharacterSet.controlCharacters.contains($0) }.map(Character.init))
        while clean.utf8.count > 200 { clean.removeLast() }
        if clean.isEmpty || clean == "." || clean == ".." { clean = "Folder" }
        var name = clean, number = 2
        while taken.contains(where: { $0.caseInsensitiveCompare(name) == .orderedSame }) {
            name = "\(clean) (\(number))"
            number += 1
        }
        return name
    }

    /// Where a picked folder is now. Nothing when it's gone, or its app is.
    private func url(of folder: Folder) -> URL? {
        var stale = false
        guard let url = try? URL(resolvingBookmarkData: folder.bookmark, options: [], relativeTo: nil, bookmarkDataIsStale: &stale) else { return nil }
        if stale, let fresh = OutgoingSources.withAccess(to: url, { try? OutgoingSources.bookmark(url) }) {
            // Moved or renamed since: keep the new place.
            _ = try? picked.change { picked in
                guard let index = picked.firstIndex(where: { $0.id == folder.id }) else { return }
                picked[index].bookmark = fresh
            }
        }
        return url
    }

    // MARK: Paths

    /// 1 to 32 names with a slash between them, none of them a way out (storage.md §2).
    static func isValid(_ path: String) -> Bool {
        guard !path.isEmpty, path.utf8.count <= 1024 else { return false }
        let names = path.split(separator: "/", omittingEmptySubsequences: false)
        return names.count <= 32 && names.allSatisfy { name in
            !name.isEmpty && name.utf8.count <= 255 && name != "." && name != ".." && !name.contains("\\")
                && !name.unicodeScalars.contains { CharacterSet.controlCharacters.contains($0) }
        }
    }

    /// iOS's own and ours: half a file, a preview, the bin.
    static func isHidden(_ name: String) -> Bool {
        name.hasPrefix(".nectarlink") || name == ".Trash" || name == ".DS_Store"
    }

    /// A path without links in it, as the system sees it.
    private static func real(_ path: String) -> String? {
        guard let found = realpath(path, nil) else { return nil }
        defer { free(found) }
        return String(cString: found)
    }

    private static func isInside(_ path: String, _ root: String) -> Bool {
        path == root || path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
    }

    /// A place in one of the shared folders.
    private struct Place {
        /// The folder itself, as iOS opens it, and without links.
        var root: URL
        var realRoot: String
        /// The way inside. Empty for the folder itself.
        var names: [String]

        var url: URL { names.reduce(root) { $0.appending(path: $1) } }
    }

    /// Finds `path` and calls `body` while iOS lets the app in there.
    private func at<T>(_ path: String, _ body: (Place) throws -> T) throws -> T {
        guard Self.isValid(path) else { throw StorageFailure.Invalid(reason: "not a path") }
        var names = path.split(separator: "/").map(String.init)
        let first = names.removeFirst()
        guard !names.contains(where: Self.isHidden) else { throw StorageFailure.NotFound }
        let root: URL
        if first == Self.ownName {
            root = own
        } else {
            guard let folder = folders.first(where: { $0.name == first }), let url = url(of: folder) else { throw StorageFailure.NotFound }
            root = url
        }
        return try OutgoingSources.withAccess(to: root) {
            guard let real = Self.real(root.path) else { throw StorageFailure.NotFound }
            return try body(Place(root: root, realRoot: real, names: names))
        }
    }

    /// Something that's there, wherever links on the way to it lead, as long as that's inside.
    private static func existing(_ place: Place) throws -> URL {
        guard let real = real(place.url.path) else { throw StorageFailure.NotFound }
        guard isInside(real, place.realRoot) else { throw StorageFailure.Denied }
        return place.url
    }

    /// Something that's there itself, a link as a link. Never the shared folder.
    private static func entry(_ place: Place) throws -> (url: URL, isLink: Bool, isFolder: Bool) {
        guard let name = place.names.last else { throw StorageFailure.Denied }
        var parent = place
        parent.names.removeLast()
        let url = try existing(parent).appending(path: name)
        var about = stat()
        guard lstat(url.path, &about) == 0 else { throw StorageFailure.NotFound }
        let kind = about.st_mode & S_IFMT
        return (url, kind == S_IFLNK, kind == S_IFDIR)
    }

    /// Something that may not be there yet. What's there of the way to it has to lead inside.
    private static func target(_ place: Place) throws -> URL {
        guard !place.names.isEmpty else { throw StorageFailure.Denied }
        var known = place
        while real(known.url.path) == nil {
            // A link to nowhere: following it would make something outside.
            var about = stat()
            if lstat(known.url.path, &about) == 0 { throw StorageFailure.Denied }
            guard !known.names.isEmpty else { throw StorageFailure.NotFound }
            known.names.removeLast()
        }
        _ = try existing(known)
        return place.url
    }

    // MARK: What a PC asks

    func list(_ path: String) throws -> [StorageEntry] {
        guard !path.isEmpty else { return top() }
        return try at(path) { place in
            let folder = try Self.existing(place)
            var isFolder: ObjCBool = false
            guard FileManager.default.fileExists(atPath: folder.path, isDirectory: &isFolder), isFolder.boolValue else { throw StorageFailure.NotFound }
            let names: [String]
            do { names = try FileManager.default.contentsOfDirectory(atPath: folder.path) } catch { throw Self.explain(error) }
            watching.withLock { $0 }?(path, folder)
            return names.compactMap { name in
                guard Self.isValid(name), !Self.isHidden(name) else { return nil }
                var inside = place
                inside.names.append(name)
                guard let url = try? Self.existing(inside) else { return nil }
                return Self.entry(named: name, at: url)
            }
        }
    }

    private func top() -> [StorageEntry] {
        let ours = StorageEntry(name: Self.ownName, size: 0, modified: Self.about(own)?.modified ?? 0, isDir: true)
        return [ours] + folders.compactMap { folder in
            // One whose app is gone isn't there any more.
            guard let url = url(of: folder) else { return nil }
            return OutgoingSources.withAccess(to: url) {
                Self.about(url).map { StorageEntry(name: folder.name, size: 0, modified: $0.modified, isDir: true) }
            }
        }
    }

    private static func entry(named name: String, at url: URL) -> StorageEntry? {
        guard let about = about(url), about.isFolder || about.isFile else { return nil }
        return StorageEntry(name: name, size: about.isFolder ? 0 : about.size, modified: about.modified, isDir: about.isFolder)
    }

    /// Follows links: the caller has checked where they lead.
    private static func about(_ url: URL) -> (size: UInt64, modified: Int64, isFolder: Bool, isFile: Bool)? {
        var about = stat()
        guard stat(url.path, &about) == 0 else { return nil }
        let kind = about.st_mode & S_IFMT
        let time = modified(about)
        return (UInt64(clamping: about.st_size), Int64(time.tv_sec) * 1000 + Int64(time.tv_nsec) / 1_000_000, kind == S_IFDIR, kind == S_IFREG)
    }

    private static func modified(_ about: stat) -> timespec {
        #if canImport(Darwin)
        about.st_mtimespec
        #else
        about.st_mtim
        #endif
    }

    /// What a file is. It's opened only when the core reads it (`open`).
    func read(_ path: String) throws -> StorageReadFile {
        try at(path) { place in
            guard let about = Self.about(try Self.existing(place)), about.isFile, let name = place.names.last else { throw StorageFailure.NotFound }
            return StorageReadFile(source: .uri(name: name, uri: "\(Self.scheme):\(path)", folder: nil), size: about.size, modified: about.modified)
        }
    }

    /// Opens a file `read` named. The core closes it. Blocks while iCloud Drive fetches it.
    func open(_ address: String) -> Int32? {
        guard address.hasPrefix(Self.scheme + ":") else { return nil }
        return try? at(String(address.dropFirst(Self.scheme.count + 1))) { place in
            let url = try Self.existing(place)
            guard let known = Self.about(url), known.isFile else { throw StorageFailure.NotFound }
            var end: DispatchWorkItem?
            defer { end?.cancel() }
            return try OutgoingSources.coordinated(url, cancel: { cancel in
                let stop = DispatchWorkItem { cancel() }
                DispatchQueue.global().asyncAfter(deadline: .now() + Self.fetchLimit, execute: stop)
                end = stop
            }) { file in
                // Where it leads, checked once more and then followed no further.
                guard let real = Self.real(file.path), Self.isInside(real, place.realRoot) else { throw StorageFailure.Denied }
                let descriptor = Darwin.open(real, O_RDONLY | O_CLOEXEC | O_NOFOLLOW)
                guard descriptor >= 0 else { throw StorageFailure.Denied }
                return descriptor
            }
        }
    }

    /// Lets `body` at a file, for a small picture of it.
    func withFile<T>(_ path: String, _ body: (URL) throws -> T) throws -> T {
        try at(path) { place in
            let url = try Self.existing(place)
            guard Self.about(url)?.isFile == true else { throw StorageFailure.NotFound }
            return try body(url)
        }
    }

    /// Puts a file that has come whole in its place, over one that's there.
    func write(_ path: String, staged: String, modified: Int64?) throws -> StorageWriteDone {
        try at(path) { place in
            let target = try Self.target(place)
            try Self.makeFolder(target.deletingLastPathComponent(), in: place)
            try Self.changing(target, .forReplacing) { target in
                if let there = Self.about(target), there.isFolder { throw StorageFailure.Failed(reason: "a folder has that name") }
                try Self.move(staged, over: target)
                if let modified, modified >= 0 {
                    // Another app's folder may not take a date. The answer says the one it has.
                    try? FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: Double(modified) / 1000)], ofItemAtPath: target.path)
                }
            }
            guard let about = Self.about(target) else { throw StorageFailure.NotFound }
            return StorageWriteDone(size: about.size, modified: about.modified)
        }
    }

    func makeFolder(_ path: String) throws {
        try at(path) { place in
            let target = try Self.target(place)
            if let there = Self.about(target), !there.isFolder { throw StorageFailure.Failed(reason: "a file has that name") }
            try Self.makeFolder(target, in: place)
        }
    }

    func rename(_ from: String, to: String, replace: Bool) throws {
        guard Self.isValid(from), Self.isValid(to) else { throw StorageFailure.Invalid(reason: "not a path") }
        // Two folders can be on two drives, and the PC copies then.
        guard from.split(separator: "/").first == to.split(separator: "/").first else {
            throw StorageFailure.Failed(reason: "can't move between two shared folders")
        }
        try at(from) { place in
            let source = try Self.entry(place)
            var there = place
            there.names = to.split(separator: "/").dropFirst().map(String.init)
            guard !there.names.contains(where: Self.isHidden) else { throw StorageFailure.Denied }
            let target = try Self.target(there)
            // A folder can't go into itself.
            guard !Self.isInside(target.path, source.url.path) || target.path == source.url.path else { throw StorageFailure.Denied }
            var about = stat()
            if lstat(target.path, &about) == 0, target.path != source.url.path {
                let isFile = about.st_mode & S_IFMT == S_IFREG
                guard replace, isFile, !source.isFolder, !source.isLink else {
                    throw StorageFailure.Failed(reason: "a file or folder with that name already exists")
                }
            }
            try Self.makeFolder(target.deletingLastPathComponent(), in: there)
            try Self.changing(source.url, .forMoving) { source in
                guard Darwin.rename(source.path, target.path) == 0 else { throw Self.lastError() }
            }
        }
    }

    /// Without `confirmed` it goes to the bin, which the Files app shows as Recently Deleted.
    func delete(_ path: String, confirmed: Bool) throws {
        try at(path) { place in
            let entry = try Self.entry(place)
            try Self.changing(entry.url, .forDeleting) { url in
                guard confirmed else {
                    do { try FileManager.default.trashItem(at: url, resultingItemURL: nil) } catch { throw StorageFailure.Denied }
                    return
                }
                do { try FileManager.default.removeItem(at: url) } catch { throw Self.explain(error) }
            }
        }
    }

    func removeEmptyFolder(_ path: String) throws {
        try at(path) { place in
            let entry = try Self.entry(place)
            guard entry.isFolder else { throw StorageFailure.NotFound }
            // The system deletes no folder with something in it.
            try Self.changing(entry.url, .forDeleting) { url in
                guard rmdir(url.path) == 0 else { throw Self.lastError() }
            }
        }
    }

    // MARK: Inside

    private static func makeFolder(_ url: URL, in place: Place) throws {
        do { try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true) } catch { throw explain(error) }
        guard let real = real(url.path), isInside(real, place.realRoot) else { throw StorageFailure.Denied }
    }

    /// In one step where both are on one drive. Otherwise it's copied beside its place first, so
    /// a copy that fails leaves what was there.
    private static func move(_ staged: String, over target: URL) throws {
        if Darwin.rename(staged, target.path) == 0 { return }
        guard errno == EXDEV || errno == EPERM || errno == EACCES else { throw lastError() }
        let beside = target.deletingLastPathComponent().appending(path: ".nectarlink-part-\(UUID().uuidString)")
        do {
            try FileManager.default.copyItem(atPath: staged, toPath: beside.path)
        } catch {
            try? FileManager.default.removeItem(at: beside)
            throw explain(error)
        }
        guard Darwin.rename(beside.path, target.path) == 0 else {
            let error = lastError()
            try? FileManager.default.removeItem(at: beside)
            throw error
        }
    }

    /// Changes something together with iCloud Drive and other apps that have it open.
    private static func changing(_ url: URL, _ how: NSFileCoordinator.WritingOptions, _ change: (URL) throws -> Void) throws {
        var failed: NSError?
        var result: Result<Void, any Error>?
        NSFileCoordinator().coordinate(writingItemAt: url, options: how, error: &failed) { place in
            result = Result { try change(place) }
        }
        if let failed { throw explain(failed) }
        try result?.get()
    }

    private static func lastError() -> StorageFailure {
        switch errno {
        case ENOSPC, EDQUOT: .NoSpace
        case ENOENT: .NotFound
        case EACCES, EPERM, EROFS: .Denied
        case let code: .Failed(reason: String(cString: strerror(code)))
        }
    }

    /// Never with a name or a path in it: the reason goes over to the PC and into logs.
    private static func explain(_ error: any Error) -> StorageFailure {
        if let failure = error as? StorageFailure { return failure }
        if TransferWords.isFull(error) { return .NoSpace }
        switch (error as? CocoaError)?.code {
        case .fileNoSuchFile?, .fileReadNoSuchFile?: return .NotFound
        case .fileReadNoPermission?, .fileWriteNoPermission?, .fileWriteVolumeReadOnly?: return .Denied
        default: return .Failed(reason: "error \((error as NSError).code)")
        }
    }
}
