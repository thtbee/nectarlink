// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers

@testable import NectarLink

/// What a copied picture becomes on its way to a PC.
@Suite("Copied pictures")
struct CopiedPictureTests {
    /// 80 × 60: red on the left, blue on the right, or see-through there.
    static func file(_ type: UTType, turn: CGImagePropertyOrientation? = nil, seeThrough: Bool = false) throws -> Data {
        let alpha: CGImageAlphaInfo = seeThrough ? .premultipliedLast : .noneSkipLast
        let space = try #require(CGColorSpace(name: CGColorSpace.sRGB))
        let context = try #require(CGContext(
            data: nil, width: 80, height: 60, bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: alpha.rawValue
        ))
        context.setFillColor(red: 1, green: 0, blue: 0, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: 40, height: 60))
        if !seeThrough {
            context.setFillColor(red: 0, green: 0, blue: 1, alpha: 1)
            context.fill(CGRect(x: 40, y: 0, width: 40, height: 60))
        }
        let out = NSMutableData()
        let target = try #require(CGImageDestinationCreateWithData(out, type.identifier as CFString, 1, nil))
        let facts: [CFString: Any] = turn.map { [kCGImagePropertyOrientation: $0.rawValue] } ?? [:]
        let image = try #require(context.makeImage())
        CGImageDestinationAddImage(target, image, facts as CFDictionary)
        try #require(CGImageDestinationFinalize(target))
        return out as Data
    }

    /// The pixels as a PC takes them, without any turn: the size, and a colour from the middle
    /// of the top and of the bottom, or of the left and of the right.
    private struct Seen {
        var width = 0, height = 0
        var pixel: (Int, Int) -> [UInt8]

        init(_ data: Data) throws {
            let source = try #require(CGImageSourceCreateWithData(data as CFData, nil))
            let image = try #require(CGImageSourceCreateImageAtIndex(source, 0, nil))
            let (width, height) = (image.width, image.height)
            let space = try #require(CGColorSpace(name: CGColorSpace.sRGB))
            let context = try #require(CGContext(
                data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ))
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            let drawn = try #require(context.data)
            let bytes = Data(bytes: drawn, count: width * height * 4)
            self.width = width
            self.height = height
            pixel = { x, y in Array(bytes[(y * width + x) * 4 ..< (y * width + x) * 4 + 4]) }
        }

        func isRed(_ x: Int, _ y: Int) -> Bool { pixel(x, y)[0] > 200 && pixel(x, y)[2] < 60 }
        func isBlue(_ x: Int, _ y: Int) -> Bool { pixel(x, y)[2] > 200 && pixel(x, y)[0] < 60 }
    }

    @Test("a PNG or JPEG that stands upright goes as it is", arguments: [(UTType.png, "image/png"), (.jpeg, "image/jpeg")])
    func asItIs(type: UTType, mime: String) async throws {
        for file in [try Self.file(type), try Self.file(type, turn: .up)] {
            #expect(await CopiedPicture.make(from: file) == CopiedPicture(mime: mime, data: file))
        }
        let clear = try Self.file(.png, seeThrough: true)
        #expect(await CopiedPicture.make(from: clear)?.data == clear)
    }

    @Test("a turned photo is written upright, as a PC doesn't turn it", arguments: [UTType.jpeg, .heic])
    func turned(type: UTType) async throws {
        let file = try Self.file(type, turn: .right)
        let picture = try #require(await CopiedPicture.make(from: file))
        #expect(picture.mime == "image/jpeg" && picture.data.starts(with: [0xFF, 0xD8, 0xFF]))
        let seen = try Seen(picture.data)
        #expect(seen.width == 60 && seen.height == 80)
        #expect(seen.isRed(30, 10) && seen.isBlue(30, 70))
        // Nothing beside it says to turn it once more.
        #expect(await CopiedPicture.make(from: picture.data) == picture)
    }

    @Test("other formats become a JPEG, or a PNG when they're see-through")
    func otherFormats() async throws {
        for type in [UTType.heic, .tiff] {
            let (file, clearFile) = try (Self.file(type), Self.file(type, seeThrough: true))
            let picture = try #require(await CopiedPicture.make(from: file))
            let seen = try Seen(picture.data)
            #expect(picture.mime == "image/jpeg" && seen.width == 80 && seen.height == 60)
            #expect(seen.isRed(10, 30) && seen.isBlue(70, 30))

            let clear = try #require(await CopiedPicture.make(from: clearFile))
            let shows = try Seen(clear.data)
            #expect(clear.mime == "image/png" && clear.data.starts(with: [0x89, 0x50, 0x4E, 0x47]))
            #expect(shows.isRed(10, 30) && shows.pixel(70, 30)[3] == 0)
        }
    }

    @Test("one that's too large is written smaller")
    func tooLarge() async throws {
        let file = try Self.file(.tiff), limit = 8_000
        #expect(file.count > limit)
        let picture = try #require(await CopiedPicture.make(from: file, limit: limit))
        #expect(picture.data.count <= limit)
        #expect(await CopiedPicture.make(from: file, limit: 10) == nil)
    }

    @Test("what's no picture isn't one")
    func noPicture() async {
        #expect(await CopiedPicture.make(from: Data("not a picture".utf8)) == nil)
        #expect(await CopiedPicture.make(from: Data()) == nil)
    }
}
