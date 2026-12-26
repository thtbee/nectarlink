// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import QuickLookThumbnailing
import Synchronization
import UniformTypeIdentifiers
import UIKit

/// Small pictures of photos and videos in the shared folders (docs/protocol/storage.md §3.6).
enum FolderPictures {
    static let side = 256
    static let limit = 32 * 1024
    /// The PC asks for a screenful at a time and doesn't wait long for any of them.
    private static let patience = DispatchTimeInterval.seconds(5)
    /// More at once would only take memory from each other.
    private static let atOnce = DispatchSemaphore(value: 3)

    /// Blocks. On one of the core's threads.
    static func thumbnail(of path: String, in folders: SharedFolders) throws -> Data {
        let type = UTType(filenameExtension: (path as NSString).pathExtension)
        guard let type, type.conforms(to: .image) || type.conforms(to: .movie) else { throw StorageFailure.Unsupported }
        guard atOnce.wait(timeout: .now() + patience) == .success else { throw StorageFailure.Failed(reason: "too many pictures at once") }
        defer { atOnce.signal() }
        return try folders.withFile(path) { file in
            let request = QLThumbnailGenerator.Request(
                fileAt: file, size: CGSize(width: side, height: side), scale: 1, representationTypes: .thumbnail
            )
            let made = Mutex<UIImage?>(nil), done = DispatchSemaphore(value: 0)
            QLThumbnailGenerator.shared.generateBestRepresentation(for: request) { found, _ in
                made.withLock { $0 = found?.uiImage }
                done.signal()
            }
            guard done.wait(timeout: .now() + patience) == .success else {
                QLThumbnailGenerator.shared.cancel(request)
                throw StorageFailure.Failed(reason: "the picture took too long")
            }
            guard let image = made.withLock({ $0 }), let data = PhotoLibrary.jpeg(image, side: side, limit: limit) else { throw StorageFailure.NotFound }
            return data
        }
    }
}
