// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import ImageIO
import UniformTypeIdentifiers

/// A copied picture as a PC's clipboard takes it: a PNG or JPEG that stands upright by itself.
///
/// A PC puts the pixels on its clipboard as they are, without the turn a JPEG may have written
/// beside them. It also knows a picture that comes back by its pixels, so both have to agree.
struct CopiedPicture: Equatable, Sendable {
    /// `image/png` or `image/jpeg`.
    var mime: String
    var data: Data

    /// The most a clipboard takes (docs/protocol/clipboard.md).
    static let limit = 32 * 1024 * 1024

    /// What can go as it is stays byte for byte. HEIC, WebP and the like, a turned picture and
    /// one that's too large are written anew: as PNG when it's see-through, or else as JPEG.
    /// Nil when it's no picture.
    @concurrent
    static func make(from data: Data, limit: Int = CopiedPicture.limit) async -> CopiedPicture? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let type = CGImageSourceGetType(source).flatMap({ UTType($0 as String) }) else { return nil }
        let facts = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let isUpright = (facts?[kCGImagePropertyOrientation] as? Int ?? 1) == 1
        if isUpright, data.count <= limit, type == .png || type == .jpeg {
            return CopiedPicture(mime: type == .png ? "image/png" : "image/jpeg", data: data)
        }
        let isSeeThrough = facts?[kCGImagePropertyHasAlpha] as? Bool == true
        for side in [8192, 4096, 2048] {
            guard let image = upright(source, side: side) else { return nil }
            if isSeeThrough, let png = write(image, .png), png.count <= limit {
                return CopiedPicture(mime: "image/png", data: png)
            }
            if !isSeeThrough, let jpeg = write(image, .jpeg), jpeg.count <= limit {
                return CopiedPicture(mime: "image/jpeg", data: jpeg)
            }
        }
        return nil
    }

    private static func upright(_ source: CGImageSource, side: Int) -> CGImage? {
        CGImageSourceCreateThumbnailAtIndex(source, 0, [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: side,
        ] as CFDictionary)
    }

    private static func write(_ image: CGImage, _ type: UTType) -> Data? {
        let out = NSMutableData()
        guard let target = CGImageDestinationCreateWithData(out, type.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(target, image, [
            kCGImageDestinationLossyCompressionQuality: 0.92,
            // In sRGB: what a PC takes the pixels for.
            kCGImageDestinationOptimizeColorForSharing: true,
        ] as CFDictionary)
        return CGImageDestinationFinalize(target) ? out as Data : nil
    }
}
