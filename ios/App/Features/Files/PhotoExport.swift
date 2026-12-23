// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkShared
import PhotosUI
import Synchronization
import UniformTypeIdentifiers

/// Takes photos and videos out of Apple's picker as they are in the library: the original
/// file, not a converted one. The picker runs outside the app and hands over a temporary
/// copy, fetched from iCloud first when it isn't on the iPhone. That copy is moved into the
/// batch, so nothing is written twice.
enum PhotoExport {
    /// What one picked photo gives: its file, and for a Live Photo its video when wanted.
    struct Exported: Sendable {
        var items: [OutgoingSources.Item]
    }

    /// The file to ask the picker for: the best of what it offers. A picked item lists its
    /// original first; Live Photos are listed as such, before the picture.
    static func original(of types: [UTType]) -> UTType? {
        let livePhoto: Set<UTType> = [.livePhoto, liveBundle]
        let real = types.filter { !livePhoto.contains($0) }
        return real.first { $0.conforms(to: .movie) || $0.conforms(to: .image) } ?? real.first { $0.conforms(to: .data) }
    }

    static let liveBundle = UTType(importedAs: "com.apple.live-photo-bundle", conformingTo: .package)

    static func isLive(_ types: [UTType]) -> Bool {
        types.contains(.livePhoto) || types.contains(liveBundle)
    }

    /// Moves the provider's file for `provider` to `folder/items/<number>` and says what it is.
    /// `fraction` hears how far iCloud is, from 0 to 1.
    static func export(
        _ provider: NSItemProvider, liveVideo: Bool, to folder: URL, number: @escaping @Sendable () -> Int,
        fraction: @escaping @Sendable (Double) -> Void
    ) async throws -> [OutgoingSources.Item] {
        let types = provider.registeredContentTypes
        if liveVideo, types.contains(liveBundle) {
            let pair = try await load(provider, as: liveBundle, fraction: fraction) { bundle, _ in
                try takeParts(of: bundle, to: folder, number: number)
            }
            if !pair.isEmpty { return pair }
        }
        guard let type = original(of: types) else { throw CocoaError(.fileReadUnknown) }
        let suggested = provider.suggestedName
        return try await load(provider, as: type, fraction: fraction) { file, named in
            [try take(file, name: name(suggested ?? named, type: type, file: file), to: folder, number: number())]
        }
    }

    /// The still picture and the video of a Live Photo.
    private static func takeParts(of bundle: URL, to folder: URL, number: () -> Int) throws -> [OutgoingSources.Item] {
        let parts = try FileManager.default.contentsOfDirectory(at: bundle, includingPropertiesForKeys: [.contentTypeKey])
            .filter { part in
                guard let type = try? part.resourceValues(forKeys: [.contentTypeKey]).contentType else { return false }
                return type.conforms(to: .image) || type.conforms(to: .movie)
            }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
        return try parts.map { try take($0, name: $0.lastPathComponent, to: folder, number: number()) }
    }

    private static func take(_ file: URL, name: String, to folder: URL, number: Int) throws -> OutgoingSources.Item {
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

    /// `IMG_0001.HEIC`: the library's name with the ending of the file that really came.
    static func name(_ suggested: String, type: UTType, file: URL) -> String {
        let ending = file.pathExtension.isEmpty ? (type.preferredFilenameExtension ?? "") : file.pathExtension
        let known = (suggested as NSString).pathExtension
        if ending.isEmpty || known.caseInsensitiveCompare(ending) == .orderedSame { return suggested }
        return "\(suggested).\(ending)"
    }

    /// Asks for the file and hands it to `use` while it exists: it's deleted right after.
    private static func load<T: Sendable>(
        _ provider: NSItemProvider, as type: UTType, fraction: @escaping @Sendable (Double) -> Void,
        use: @escaping @Sendable (URL, String) throws -> T
    ) async throws -> T {
        let running = Mutex<(progress: Progress?, cancelled: Bool)>((nil, false))
        let watch = Mutex<NSKeyValueObservation?>(nil)
        defer { watch.withLock { $0?.invalidate() } }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                let progress = provider.loadFileRepresentation(for: type, openInPlace: false) { url, _, error in
                    guard let url else {
                        continuation.resume(throwing: error ?? CocoaError(.fileReadUnknown))
                        return
                    }
                    continuation.resume(with: Result { try use(url, url.lastPathComponent) })
                }
                watch.withLock {
                    $0 = progress.observe(\.fractionCompleted) { progress, _ in fraction(progress.fractionCompleted) }
                }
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
