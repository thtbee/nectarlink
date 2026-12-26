// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import PhotosUI
import Synchronization
import UniformTypeIdentifiers

/// Takes photos and videos out of Apple's picker as they are in the library: the original
/// file, not a converted one. The picker runs outside the app and hands over a temporary
/// copy, fetched from iCloud first when it isn't on the iPhone. That copy is moved into the
/// batch, so nothing is written twice.
///
/// A provider isn't for several threads, so it's asked on the main one. Its answers come on
/// others, and the files are moved there.
@MainActor
enum PhotoExport {
    /// Moves the provider's file for `provider` to `folder/items/<number>` and says what it is.
    /// `fraction` hears how far iCloud is, from 0 to 1.
    static func export(
        _ provider: NSItemProvider, liveVideo: Bool, to folder: URL, number: @escaping @Sendable () -> Int,
        fraction: @escaping @Sendable (Double) -> Void
    ) async throws -> [OutgoingSources.Item] {
        let types = provider.registeredContentTypes
        if liveVideo, types.contains(ItemTypes.liveBundle) {
            let pair = try await load(provider, as: ItemTypes.liveBundle, fraction: fraction) { bundle in
                try takeParts(of: bundle, to: folder, number: number)
            }
            if !pair.isEmpty { return pair }
        }
        guard let type = ItemTypes.original(of: types) else { throw CocoaError(.fileReadUnknown) }
        let suggested = provider.suggestedName
        return try await load(provider, as: type, fraction: fraction) { file in
            [try take(file, name: ItemTypes.name(suggested, type: type, file: file), to: folder, number: number())]
        }
    }

    /// The still picture and the video of a Live Photo.
    private nonisolated static func takeParts(of bundle: URL, to folder: URL, number: () -> Int) throws -> [OutgoingSources.Item] {
        let parts = try FileManager.default.contentsOfDirectory(at: bundle, includingPropertiesForKeys: [.contentTypeKey])
            .filter { part in
                guard let type = try? part.resourceValues(forKeys: [.contentTypeKey]).contentType else { return false }
                return type.conforms(to: .image) || type.conforms(to: .movie)
            }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        return try parts.map { try take($0, name: $0.lastPathComponent, to: folder, number: number()) }
    }

    private nonisolated static func take(_ file: URL, name: String, to folder: URL, number: Int) throws -> OutgoingSources.Item {
        let path = "items/\(number)"
        let target = folder.appending(path: path)
        do {
            try FileManager.default.moveItem(at: file, to: target)
        } catch {
            // Not ours to move: copy it, which shares its blocks on the same storage.
            try FileManager.default.copyItem(at: file, to: target)
        }
        try FileManager.default.setAttributes(
            [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication], ofItemAtPath: target.path
        )
        let size = try target.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        return .init(name: name, folder: nil, size: Int64(size), place: .own(path))
    }

    /// Asks for the file and hands it to `use` while it exists: it's deleted right after.
    private static func load<T: Sendable>(
        _ provider: NSItemProvider, as type: UTType, fraction: @escaping @Sendable (Double) -> Void,
        use: @escaping @Sendable (URL) throws -> T
    ) async throws -> T {
        let running = Mutex<(progress: Progress?, cancelled: Bool)>((nil, false))
        var watch: NSKeyValueObservation?
        defer { watch?.invalidate() }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let progress = provider.loadFileRepresentation(for: type, openInPlace: false) { url, _, error in
                    guard let url else {
                        continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown))
                        return
                    }
                    continuation.resume(with: Result { try use(url) })
                }
                watch = progress.observe(\.fractionCompleted) { progress, _ in fraction(progress.fractionCompleted) }
                let cancelled = running.withLock { state in
                    state.progress = progress
                    return state.cancelled
                }
                if cancelled { progress.cancel() }
            }
        } onCancel: {
            let progress = running.withLock { state in
                state.cancelled = true
                return state.progress
            }
            progress?.cancel()
        }
    }
}
