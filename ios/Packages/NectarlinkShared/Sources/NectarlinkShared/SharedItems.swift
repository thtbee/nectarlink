// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import Synchronization
import UniformTypeIdentifiers

/// Writes what another app shares into the outbox, one thing after the other. Files go from
/// disk to disk: iOS gives an extension about 120 MB, less than one long video.
///
/// A provider isn't for several threads, so it's asked on the main one. Its answers come on
/// others, and files are moved or copied there.
@MainActor
public enum SharedItems {
    /// Adds what `provider` has to `draft`. Throws when it can't be read.
    public static func add(_ provider: NSItemProvider, to draft: inout Outbox.Draft) async throws {
        switch ItemTypes.kind(of: provider.registeredContentTypes) {
        case .file(let type): try await addFile(provider, type, to: &draft)
        case .folder: try await addFolder(provider, to: &draft)
        case .link:
            let url = try await url(of: provider)
            if let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" {
                draft.add(link: url, title: provider.suggestedName ?? "")
            } else {
                // The PC only opens web pages. Any other address is still a text.
                try draft.add(text: url.absoluteString, fileName: textName)
            }
        case .text:
            if let type = ItemTypes.original(of: provider.registeredContentTypes), isFileName(provider.suggestedName) {
                // A text file doesn't always say that it's a file, but it brings its name.
                try await addFile(provider, type, to: &draft)
            } else {
                try draft.add(text: await text(of: provider), fileName: textName)
            }
        case nil: throw CocoaError(.fileReadUnsupportedScheme)
        }
    }

    static var textName: String { String(localized: "share.text_file", defaultValue: "Text") + ".txt" }

    private static func addFile(_ provider: NSItemProvider, _ type: UTType, to draft: inout Outbox.Draft) async throws {
        let place = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: place) }
        // Without a name from the app, iOS calls the copy something like "text.txt".
        var found = provider.suggestedName
        if found == nil { found = await fileName(of: provider) }
        let suggested = found
        let (name, isFolder) = try await load { done in
            provider.loadFileRepresentation(for: type, openInPlace: false) { url, _, error in
                // The file is gone once this returns, so it's moved aside right here.
                done(Result {
                    guard let url else { throw error ?? CocoaError(.fileReadUnknown) }
                    let isFolder = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true
                    do {
                        try FileManager.default.moveItem(at: url, to: place)
                    } catch {
                        try FileManager.default.copyItem(at: url, to: place)
                    }
                    return (ItemTypes.name(suggested, type: type, file: url), isFolder)
                })
            }
        }
        if isFolder {
            try add(folder: place, named: name, to: &draft)
        } else {
            try draft.add(file: place, name: name, type: type.identifier, move: true)
        }
    }

    /// The name of the file something was made from, when the app didn't say.
    static func fileName(of provider: NSItemProvider) async -> String? {
        // Lent where it lies, it still has its own name. A copy has the one iOS made up.
        if let lent = provider.registeredTypeIdentifiers(fileOptions: .openInPlace).first {
            let name = try? await load { done in
                provider.loadInPlaceFileRepresentation(forTypeIdentifier: lent) { url, isInPlace, error in
                    done(answer(isInPlace ? url?.lastPathComponent : nil, error))
                }
            }
            if let name { return name }
        }
        // Or it brings its address, which is there also when the file itself may not be opened.
        guard provider.registeredContentTypes.contains(where: { $0.conforms(to: .fileURL) }),
            let url = try? await url(of: provider), url.isFileURL, !url.lastPathComponent.isEmpty
        else { return nil }
        return url.lastPathComponent
    }

    private static func addFolder(_ provider: NSItemProvider, to draft: inout Outbox.Draft) async throws {
        let place = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: place) }
        let name = try await load { done in
            provider.loadInPlaceFileRepresentation(forTypeIdentifier: UTType.folder.identifier) { url, _, error in
                done(Result {
                    guard let url else { throw error ?? CocoaError(.fileReadUnknown) }
                    let granted = url.startAccessingSecurityScopedResource()
                    defer { if granted { url.stopAccessingSecurityScopedResource() } }
                    var failed: NSError?
                    var copied: Result<Void, any Error>?
                    NSFileCoordinator().coordinate(readingItemAt: url, options: [.withoutChanges], error: &failed) { source in
                        copied = Result { try FileManager.default.copyItem(at: source, to: place) }
                    }
                    if let failed { throw failed }
                    try copied?.get()
                    return url.lastPathComponent
                })
            }
        }
        try add(folder: place, named: name, to: &draft)
    }

    /// Adds every file in `folder`, each with the way to it.
    static func add(folder: URL, named name: String, to draft: inout Outbox.Draft) throws {
        let keys: Set<URLResourceKey> = [.isRegularFileKey, .contentTypeKey]
        guard let inside = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: Array(keys), options: [.producesRelativePathURLs]) else {
            throw CocoaError(.fileReadUnknown)
        }
        var found: [(url: URL, folder: String, type: String)] = []
        for case let url as URL in inside {
            guard let values = try? url.resourceValues(forKeys: keys), values.isRegularFile == true, url.lastPathComponent != ".DS_Store" else { continue }
            let parents = url.relativePath.split(separator: "/").dropLast().map(String.init)
            found.append((url, ([name] + parents).joined(separator: "/"), (values.contentType ?? .data).identifier))
        }
        for file in found {
            try draft.add(file: file.url, name: file.url.lastPathComponent, type: file.type, folder: file.folder, move: true)
        }
    }

    private static func url(of provider: NSItemProvider) async throws -> URL {
        try await load { done in
            provider.loadObject(ofClass: URL.self) { url, error in
                done(answer(url, error))
            }
        }
    }

    private static func text(of provider: NSItemProvider) async throws -> String {
        try await load { done in
            provider.loadObject(ofClass: String.self) { text, error in
                done(answer(text, error))
            }
        }
    }

    /// `Shopping list.txt`, and not a page's title or nothing.
    nonisolated static func isFileName(_ name: String?) -> Bool {
        guard let name, let type = UTType(filenameExtension: (name as NSString).pathExtension) else { return false }
        return !type.isDynamic
    }

    private nonisolated static func answer<T>(_ value: T?, _ error: (any Error)?) -> Result<T, any Error> {
        if let value { .success(value) } else { .failure(error ?? CocoaError(.fileReadUnknown)) }
    }

    /// Waits for one of the provider's callbacks, and stops it when the user cancels.
    private static func load<T: Sendable>(
        _ start: (@escaping @Sendable (Result<T, any Error>) -> Void) -> Progress?
    ) async throws -> T {
        let state = Mutex<(progress: Progress?, cancelled: Bool)>((nil, false))
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let progress = start { continuation.resume(with: $0) }
                let cancelled = state.withLock { state in
                    state.progress = progress
                    return state.cancelled
                }
                if cancelled { progress?.cancel() }
            }
        } onCancel: {
            let progress = state.withLock { state in
                state.cancelled = true
                return state.progress
            }
            progress?.cancel()
        }
    }
}
