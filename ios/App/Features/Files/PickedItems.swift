// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared

/// Turns what was picked in Files into the items of a batch: files, and folders with
/// everything in them. Reads names and sizes only.
enum PickedItems {
    enum Failure: Error, Equatable {
        case tooMany(limit: Int)
        /// Not one of them can be opened.
        case nothing
        case noSpace
    }

    /// Most files one transfer takes, and most folders in one another (`docs/protocol/files.md`).
    static let maxFiles = Outbox.maxFiles
    static let maxDepth = 32
    static let maxFolderBytes = 1024

    /// Adds `urls` to `batch`. What can't be read is left out and counted.
    static func add(_ urls: [URL], to batch: inout OutgoingSources.Batch) throws -> (skipped: Int, cloud: [Cloud]) {
        var skipped = 0
        var cloud: [Cloud] = []
        var folders: Set<String> = Set(batch.items.compactMap { $0.folder?.split(separator: "/").first.map(String.init) })
        for url in urls {
            try OutgoingSources.withAccess(to: url) {
                guard
                    let values = try? url.resourceValues(forKeys: Set(keys)),
                    let bookmark = try? OutgoingSources.bookmark(url)
                else {
                    skipped += 1
                    return
                }
                let number = batch.bookmarks.count
                let before = batch.items.count
                if values.isDirectory == true {
                    // A document that's really a folder, as Pages can make, goes as a folder too.
                    // Two folders of the same name picked in different places stay two.
                    let name = free(sendable(url.lastPathComponent), in: folders)
                    folders.insert(name)
                    skipped += try addFolder(url, name: name, bookmark: number, to: &batch, cloud: &cloud)
                } else {
                    guard batch.items.count < maxFiles else { throw Failure.tooMany(limit: maxFiles) }
                    if values.isMissing { cloud.append(Cloud(item: batch.items.count)) }
                    batch.items.append(.init(
                        name: url.lastPathComponent, folder: nil, size: Int64(values.fileSize ?? 0),
                        place: .picked(bookmark: number, path: nil)
                    ))
                }
                if batch.items.count > before { batch.bookmarks.append(bookmark) }
            }
        }
        guard !batch.items.isEmpty else { throw Failure.nothing }
        return (skipped, cloud)
    }

    /// An item whose bytes are still in iCloud.
    struct Cloud: Equatable, Sendable {
        var item: Int
    }

    private static let keys: [URLResourceKey] = [
        .isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey, .fileSizeKey,
        .isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey,
    ]

    private static func addFolder(
        _ root: URL, name: String, bookmark: Int, to batch: inout OutgoingSources.Batch, cloud: inout [Cloud]
    ) throws -> Int {
        var skipped = 0
        let inside = FileManager.default.enumerator(
            at: root, includingPropertiesForKeys: keys, options: [.producesRelativePathURLs],
            errorHandler: { _, _ in
                skipped += 1
                return true
            }
        )
        guard let inside else { return 1 }
        for case let url as URL in inside {
            guard let values = try? url.resourceValues(forKeys: Set(keys)) else {
                skipped += 1
                continue
            }
            // A link could lead out of the folder that was picked.
            guard values.isRegularFile == true, values.isSymbolicLink != true else { continue }
            guard url.lastPathComponent != ".DS_Store" else { continue }
            guard batch.items.count < maxFiles else { throw Failure.tooMany(limit: maxFiles) }
            let path = url.relativePath
            let folder = ([name] + path.split(separator: "/").dropLast().map { sendable(String($0)) }).joined(separator: "/")
            guard folder.split(separator: "/").count <= maxDepth, folder.utf8.count <= maxFolderBytes else {
                skipped += 1
                continue
            }
            if values.isMissing { cloud.append(Cloud(item: batch.items.count)) }
            batch.items.append(.init(
                name: url.lastPathComponent, folder: folder, size: Int64(values.fileSize ?? 0),
                place: .picked(bookmark: bookmark, path: path)
            ))
        }
        return skipped
    }

    /// A folder's name as the core takes it: a character it refuses becomes `_`. Files' names
    /// are cleaned by the core itself.
    static func sendable(_ name: String) -> String {
        String(String.UnicodeScalarView(name.unicodeScalars.map { $0 == "\\" || $0.properties.generalCategory == .control ? "_" : $0 }))
    }

    /// `name`, or `name (2)` and so on when it's taken.
    static func free(_ name: String, in taken: Set<String>) -> String {
        guard taken.contains(name) else { return name }
        let base = (name as NSString).deletingPathExtension
        let ending = (name as NSString).pathExtension
        for number in 2... {
            let next = ending.isEmpty ? "\(base) (\(number))" : "\(base) (\(number)).\(ending)"
            if !taken.contains(next) { return next }
        }
        return name
    }
}

private extension URLResourceValues {
    /// Only its name is on the iPhone.
    var isMissing: Bool {
        isUbiquitousItem == true && ubiquitousItemDownloadingStatus == .notDownloaded
    }
}
