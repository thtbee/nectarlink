// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import Foundation
import NectarlinkCore

/// The folders of the made-up PC, for previews and UI tests. The app you install has none of it.
enum PCFilesPreview {
    static func list(_ path: String) throws -> [RemoteStorageEntry] {
        let day: Int64 = 86_400_000, now = Int64(Date.now.timeIntervalSince1970 * 1000)
        func file(_ name: String, _ size: UInt64, _ days: Int64) -> RemoteStorageEntry {
            RemoteStorageEntry(name: name, path: path.isEmpty ? name : "\(path)/\(name)", kind: "file", size: size, modified: now - days * day)
        }
        func folder(_ name: String) -> RemoteStorageEntry {
            RemoteStorageEntry(name: name, path: path.isEmpty ? name : "\(path)/\(name)", kind: "dir", size: 0, modified: now)
        }
        switch path {
        case "": return ["Desktop", "Documents", "Downloads", "Pictures"].map(folder)
        case "Documents":
            return [
                file("Page 10.txt", 900, 3), file("Page 2.txt", 900, 3), folder("Taxes"),
                file("A rather long name for an invoice, March 2026.pdf", 240_000, 30), file("Shopping list.txt", 21, 0),
                file("Holiday.mov", 2_400_000_000, 9), file("Song.mp3", 4_100_000, 400),
            ]
        case "Documents/Taxes": return []
        case "Pictures": return [file("Beach.heic", 3_100_000, 12), file("Garden.jpg", 2_200_000, 40)]
        default: throw NectarlinkError.NotFound
        }
    }

    /// A text is there at once; anything else stays on its way, to be looked at.
    static func save(_ path: String, in folder: String) throws -> Transfer {
        let name = path.split(separator: "/").last.map(String.init) ?? path
        let size = try list(path.split(separator: "/").dropLast().joined(separator: "/")).first { $0.name == name }?.size ?? 0
        guard name.hasSuffix(".txt") else {
            return PreviewModel.transfer("fetch-\(name)", .incoming, [name], total: size, done: size / 3, .running)
        }
        let place = URL(filePath: folder, directoryHint: .isDirectory).appending(path: name)
        try FileManager.default.createDirectory(at: place.deletingLastPathComponent(), withIntermediateDirectories: true)
        try Data("Milk\nBread\nHoney\n".utf8).write(to: place)
        return PreviewModel.transfer("fetch-\(name)-\(UUID().uuidString)", .incoming, [name], total: size, done: size, .done(saved: [place.path]))
    }
}
#endif
