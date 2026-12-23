// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkCore
import Observation
import Photos
import UniformTypeIdentifiers

/// A file or folder that came from a PC, in `Documents/Received`. The Files app shows the
/// same folder, so anything can change or go there at any time.
struct ReceivedItem: Identifiable, Hashable, Sendable {
    var name: String
    var url: URL
    var isFolder: Bool
    /// Nothing for a folder: adding it up would mean reading all of it.
    var size: Int64?
    var date: Date
    var type: UTType?
    /// The PC it came from, when that's known.
    var pc: String?

    var id: String { name }

    /// Something the Photos app takes.
    var isPhotoOrVideo: Bool {
        guard let type, !isFolder else { return false }
        return type.conforms(to: .image) || type.conforms(to: .movie)
    }
}

@MainActor
@Observable
final class ReceivedStore {
    static let shared = ReceivedStore(
        root: folder,
        notes: URL.applicationSupportDirectory.appending(path: "NectarLink/received.json")
    )

    /// Where the core saves what comes (`NodeOptions.downloadsDir`).
    nonisolated static let folder = URL.documentsDirectory.appending(path: "Received", directoryHint: .isDirectory)

    /// Newest first. Nothing before the folder was read once.
    private(set) var items: [ReceivedItem]?
    /// What to open as soon as the list shows: the PC handed it over to be looked at.
    var opened: URL?
    /// What to offer to other apps as soon as the list shows.
    var shared: [URL] = []

    /// Which PC a file came from, by its name in the folder.
    struct Note: Codable, Equatable, Sendable {
        var pc: String
        var date: Date
    }

    @ObservationIgnored private let root: URL
    @ObservationIgnored private let notesFile: URL
    @ObservationIgnored private var notes: [String: Note]
    @ObservationIgnored private var watcher: (any DispatchSourceFileSystemObject)?

    init(root: URL, notes: URL) {
        self.root = root
        notesFile = notes
        self.notes = (try? Data(contentsOf: notes)).flatMap { try? JSONDecoder().decode([String: Note].self, from: $0) } ?? [:]
    }

    /// Reads the folder again.
    func reload() async {
        let root = root, notes = notes
        let items = await Task.detached { Self.list(root, notes: notes) }.value
        if items != self.items { self.items = items }
        // Notes of files that are gone, deleted in the Files app perhaps.
        let names = Set(items.map(\.name))
        if self.notes.keys.contains(where: { !names.contains($0) }) {
            self.notes = self.notes.filter { names.contains($0.key) }
            saveNotes()
        }
    }

    /// Keeps the list as the folder is, until the task that calls this ends.
    func follow() async {
        try? FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        let (changes, continuation) = AsyncStream.makeStream(of: Void.self, bufferingPolicy: .bufferingNewest(1))
        let descriptor = open(root.path, O_EVTONLY)
        var source: (any DispatchSourceFileSystemObject)?
        if descriptor >= 0 {
            let watch = DispatchSource.makeFileSystemObjectSource(fileDescriptor: descriptor, eventMask: [.write, .rename, .delete], queue: .global())
            watch.setEventHandler { @Sendable in continuation.yield() }
            watch.setCancelHandler { @Sendable in close(descriptor) }
            watch.activate()
            source = watch
        }
        defer { source?.cancel() }
        await reload()
        for await _ in changes {
            // A folder of many files changes many times.
            try? await Task.sleep(for: .milliseconds(200))
            await reload()
        }
    }

    /// The core saved a transfer's files.
    func arrived(_ saved: [String], from transfer: Transfer, pc: String) {
        for path in saved {
            notes[(path as NSString).lastPathComponent] = Note(pc: pc, date: .now)
        }
        saveNotes()
        Task { await reload() }
    }

    /// Shows what just came, once the list is on screen.
    func present(_ saved: [String], sharing: Bool) {
        let urls = saved.compactMap { url(forStored: $0) }
        if sharing { shared = urls } else { opened = urls.first }
    }

    /// Where a file is now that was saved at `path`. The path of the app's folder changes
    /// with every update of the app, so one that was written down isn't good for long.
    /// Nothing when the file is gone.
    func url(forStored path: String) -> URL? {
        Self.url(forStored: path, in: root)
    }

    nonisolated static func url(forStored path: String, in root: URL = folder) -> URL? {
        let parts = path.split(separator: "/").map(String.init)
        guard let start = parts.lastIndex(of: root.lastPathComponent), start + 1 < parts.count else { return nil }
        let inside = parts[(start + 1)...]
        guard !inside.contains("..") else { return nil }
        let url = root.appending(path: inside.joined(separator: "/"))
        return FileManager.default.fileExists(atPath: url.path) ? url : nil
    }

    // MARK: What can be done with them

    /// Deletes them for good: there's no bin for an app's own files.
    func delete(_ gone: [ReceivedItem]) async throws {
        try await Task.detached {
            for item in gone where FileManager.default.fileExists(atPath: item.url.path) {
                try FileManager.default.removeItem(at: item.url)
            }
        }.value
        await reload()
    }

    enum PhotosFailure: Error { case notAllowed }

    /// Adds pictures and videos to the photo library as they are. iOS asks once whether
    /// NectarLink may add to it; reading it isn't part of that.
    func saveToPhotos(_ chosen: [ReceivedItem]) async throws {
        let files = chosen.filter(\.isPhotoOrVideo).map { (url: $0.url, isVideo: $0.type?.conforms(to: .movie) == true) }
        guard !files.isEmpty else { return }
        let allowed = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard allowed == .authorized || allowed == .limited else { throw PhotosFailure.notAllowed }
        try await Self.add(files)
    }

    private nonisolated static func add(_ files: [(url: URL, isVideo: Bool)]) async throws {
        try await PHPhotoLibrary.shared().performChanges {
            for file in files {
                let options = PHAssetResourceCreationOptions()
                options.originalFilename = file.url.lastPathComponent
                options.shouldMoveFile = false
                PHAssetCreationRequest.forAsset().addResource(with: file.isVideo ? .video : .photo, fileURL: file.url, options: options)
            }
        }
    }

    // MARK: Inside

    private func saveNotes() {
        guard let data = try? JSONEncoder().encode(notes) else { return }
        try? FileManager.default.createDirectory(at: notesFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: notesFile, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    nonisolated static func list(_ root: URL, notes: [String: Note]) -> [ReceivedItem] {
        let keys: Set<URLResourceKey> = [.isDirectoryKey, .fileSizeKey, .addedToDirectoryDateKey, .creationDateKey, .contentTypeKey]
        // Without hidden ones: the core keeps what's still coming in a folder with a dot.
        let found = (try? FileManager.default.contentsOfDirectory(at: root, includingPropertiesForKeys: Array(keys), options: [.skipsHiddenFiles])) ?? []
        return found.compactMap { url in
            guard let values = try? url.resourceValues(forKeys: keys) else { return nil }
            let name = url.lastPathComponent
            let note = notes[name]
            let isFolder = values.isDirectory == true
            return ReceivedItem(
                name: name, url: url, isFolder: isFolder, size: isFolder ? nil : values.fileSize.map(Int64.init),
                date: note?.date ?? values.addedToDirectoryDate ?? values.creationDate ?? .distantPast,
                type: values.contentType, pc: note?.pc
            )
        }
        .sorted { ($0.date, $1.name) > ($1.date, $0.name) }
    }
}
