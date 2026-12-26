// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import os
import Synchronization

/// The file is there and can't be read now: the iPhone wasn't unlocked since it restarted, say.
/// It may work the next time.
public struct KeptFileUnreadable: Error, Equatable, Sendable {
    public init() {}
}

/// A small file that's read and written as a whole: a list of keys, of folders, of notes.
///
/// What's in it is never lost to a moment when it can't be read. No file is something else than
/// one that can't be read: that one is tried again at each call, and nothing is written before
/// one read worked. A damaged one is put aside under another name, not written over.
///
/// Readable once the iPhone was unlocked after a restart, and not in backups.
public final class KeptFile<Value: Codable & Equatable & Sendable>: Sendable {
    private let url: URL?
    private let empty: Value
    private let kept: Mutex<Value?>

    /// - Parameters:
    ///   - url: Nil keeps it in memory only.
    ///   - empty: What it is when there's no file yet.
    public init(_ url: URL?, empty: Value) {
        self.url = url
        self.empty = empty
        kept = Mutex(url == nil ? empty : nil)
    }

    /// Nil while it can't be read.
    public var value: Value? { try? read() }

    public func read() throws(KeptFileUnreadable) -> Value {
        guard let value = kept.withLock({ load(&$0) }) else { throw KeptFileUnreadable() }
        return value
    }

    /// Changes it, here and on disk, or neither. Throws `KeptFileUnreadable` while what's there
    /// isn't known, and else what went wrong with writing it.
    @discardableResult
    public func change<Result: Sendable>(_ edit: (inout Value) throws -> Result) throws -> Result {
        try kept.withLock { kept in
            guard let before = load(&kept) else { throw KeptFileUnreadable() }
            var after = before
            let result = try edit(&after)
            if after != before {
                try write(after)
                kept = after
            }
            return result
        }
    }

    // MARK: Disk

    private func load(_ kept: inout Value?) -> Value? {
        if let kept { return kept }
        guard let url else { return empty }
        let data: Data
        do {
            data = try Data(contentsOf: url)
        } catch {
            if FileTrouble.isNoFile(error) { kept = empty }
            return kept
        }
        if let value = try? JSONDecoder().decode(Value.self, from: data) {
            kept = value
        } else if putAside(url) {
            kept = empty
        }
        return kept
    }

    /// False when it can't be moved: then it stays what it is, and isn't written over either.
    private func putAside(_ url: URL) -> Bool {
        let log = Logger(subsystem: "app.nectarlink", category: "files")
        for number in 1...100 {
            let place = url.appendingPathExtension(number == 1 ? "damaged" : "damaged\(number)")
            guard !FileManager.default.fileExists(atPath: place.path) else { continue }
            guard (try? FileManager.default.moveItem(at: url, to: place)) != nil else { break }
            log.error("\(url.lastPathComponent, privacy: .public) is damaged and was put aside")
            return true
        }
        log.error("\(url.lastPathComponent, privacy: .public) is damaged and can't be put aside")
        return false
    }

    private func write(_ value: Value) throws {
        guard var url else { return }
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(value).write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }
}

public enum FileTrouble {
    /// Whether reading failed because there's nothing there. Anything else says nothing about
    /// what's in the file.
    public static func isNoFile(_ error: any Error) -> Bool {
        guard let code = (error as? CocoaError)?.code else { return false }
        return code == .fileReadNoSuchFile || code == .fileNoSuchFile
    }
}
