// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import ImageIO
import NectarlinkCore
import Testing
import UIKit
import UniformTypeIdentifiers
@testable import NectarLink

@Suite("Photos on the PC")
struct PhotoLibraryTests {
    private typealias Item = (id: String, date: Int64)

    private func page(_ items: [Item], before: Item?, limit: Int) -> [String] {
        PhotoLibrary.page(items, before: before?.date, beforeID: before?.id ?? "", limit: limit) { $0 }.map(\.id)
    }

    @Test func pagesSkipNothingAndRepeatNothing() {
        // Five of one moment, in the order Photos happens to give them.
        let items: [Item] = [("z", 9), ("b", 5), ("e", 5), ("a", 5), ("d", 5), ("c", 5), ("y", 1)]
        var seen: [String] = []
        var last: Item?
        while true {
            let ids = page(items, before: last, limit: 2)
            guard let end = ids.last, let item = items.first(where: { $0.id == end }) else { break }
            seen += ids
            last = item
        }
        #expect(seen == ["z", "e", "d", "c", "b", "a", "y"])
    }

    @Test func anIDTravelsWithoutSlashes() {
        let local = "B84E8479-475C-4727-A4A4-B77AA9980897/L0/001"
        let id = PhotoLibrary.id(local)
        #expect(!id.contains("/"))
        #expect(id.utf8.count <= 64)
        #expect(PhotoLibrary.localIdentifier(id) == local)
    }

    @Test @MainActor func aThumbnailFitsWhatThePCTakes() throws {
        let size = CGSize(width: 1200, height: 800)
        let noise = UIGraphicsImageRenderer(size: size).image { context in
            for x in stride(from: 0, to: 1200, by: 4) {
                for y in stride(from: 0, to: 800, by: 4) {
                    UIColor(hue: .random(in: 0...1), saturation: 1, brightness: 1, alpha: 1).setFill()
                    context.fill(CGRect(x: x, y: y, width: 4, height: 4))
                }
            }
        }
        let data = try #require(PhotoLibrary.jpeg(noise, side: 256, limit: 32 * 1024))
        let small = try #require(UIImage(data: data))
        #expect(data.count <= 32 * 1024)
        #expect(max(small.size.width, small.size.height) <= 256)
        #expect(small.size.width > small.size.height)
    }

    @Test func aConvertedPhotoIsUprightAndKeepsItsDate() throws {
        let folder = try temporaryFolder()
        let original = folder.appending(path: "a.heic"), jpeg = folder.appending(path: "a.jpg")
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let picture = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 20), format: format).image {
            UIColor.orange.setFill()
            $0.fill(CGRect(x: 0, y: 0, width: 40, height: 20))
        }
        let target = try #require(CGImageDestinationCreateWithURL(original as CFURL, UTType.heic.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(target, try #require(picture.cgImage), [
            // Turned a quarter: it's taller than wide when looked at.
            kCGImagePropertyOrientation: 6,
            kCGImagePropertyExifDictionary: [kCGImagePropertyExifDateTimeOriginal: "2026:12:24 10:00:00"],
        ] as CFDictionary)
        #expect(CGImageDestinationFinalize(target))

        #expect(PhotoLibrary.convert(original, to: jpeg))
        let source = try #require(CGImageSourceCreateWithURL(jpeg as CFURL, nil))
        let properties = try #require(CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any])
        #expect(properties[kCGImagePropertyPixelWidth] as? Int == 20)
        #expect(properties[kCGImagePropertyPixelHeight] as? Int == 40)
        #expect((properties[kCGImagePropertyOrientation] as? Int ?? 1) == 1)
        let exif = properties[kCGImagePropertyExifDictionary] as? [CFString: Any]
        #expect(exif?[kCGImagePropertyExifDateTimeOriginal] as? String == "2026:12:24 10:00:00")
        #expect(!PhotoLibrary.convert(folder.appending(path: "none"), to: jpeg))
    }

    /// A backup of a large library would fill the iPhone with copies otherwise.
    @Test func sentOriginalsAreTakenAwayAtOnce() throws {
        let exports = try temporaryFolder()
        let library = PhotoLibrary(exports: exports)
        for name in ["one", "two"] {
            let folder = exports.appending(path: name, directoryHint: .isDirectory)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try Data([1]).write(to: folder.appending(path: "original"))
        }
        library.isDone(exports.appending(path: "one/original").path(percentEncoded: false))
        #expect(try FileManager.default.contentsOfDirectory(atPath: exports.path) == ["two"])
        // Never anything that isn't its own.
        let other = try temporaryFolder().appending(path: "original")
        try Data([1]).write(to: other)
        library.isDone(other.path(percentEncoded: false))
        #expect(FileManager.default.fileExists(atPath: other.path(percentEncoded: false)))
        // Left behind when the app was stopped: gone at the next start.
        library.clearExports(before: .now - 3600)
        #expect(try FileManager.default.contentsOfDirectory(atPath: exports.path) == ["two"])
        library.clearExports(before: .now + 1)
        #expect(try FileManager.default.contentsOfDirectory(atPath: exports.path).isEmpty)
    }

    @Test func theNextPageStartsRightAfterTheLast() {
        let dates: [Int64] = [9, 7, 7, 7, 4, 0]
        let first = { PhotoLibrary.first(of: dates.count, notAfter: $0) { dates[$0] } }
        #expect(first(10) == 0)
        #expect(first(9) == 0)
        #expect(first(8) == 1)
        // All of the same moment again: `page` leaves out the ones that were there.
        #expect(first(7) == 1)
        #expect(first(5) == 4)
        #expect(first(0) == 5)
        #expect(first(-1) == 6)
        #expect(PhotoLibrary.first(of: 0, notAfter: 5) { _ in 0 } == 0)
    }

    @Test func anEditedPhotoKeepsItsName() {
        #expect(PhotoLibrary.name("FullSizeRender.jpeg", isEdited: true, own: "IMG_0042.HEIC") == "IMG_0042.jpeg")
        #expect(PhotoLibrary.name("FullSizeRender.mov", isEdited: true, own: "IMG_0042.HEIC") == "IMG_0042.mov")
        #expect(PhotoLibrary.name("IMG_0042.HEIC", isEdited: false, own: "IMG_0042.HEIC") == "IMG_0042.HEIC")
        #expect(PhotoLibrary.name("FullSizeRender.jpeg", isEdited: true, own: nil) == "FullSizeRender.jpeg")
    }
}

@Suite("Contacts on the PC")
struct ContactBookTests {
    private let zoe = ContactBook.Entry(id: "1", name: "Zoë Álvarez", numbers: [.init(number: "+44 (0)20 7946-0123", label: "home")])
    private let adam = ContactBook.Entry(id: "2", name: "Adam", numbers: [.init(number: "555 0199", label: nil)])

    @Test func findsByNameAndNumber() {
        #expect(ContactBook.matches(zoe, "zoe"))
        #expect(ContactBook.matches(zoe, "ALVAREZ"))
        #expect(ContactBook.matches(zoe, "7946 01"))
        #expect(!ContactBook.matches(adam, "7946"))
        // Digits inside words don't look through every number.
        #expect(!ContactBook.matches(adam, "route 55"))
    }

    @Test func pagesThroughWhatMatches() {
        let all = [adam, zoe]
        #expect(ContactBook.page(all, query: nil, offset: 1, limit: 5) == [zoe])
        #expect(ContactBook.page(all, query: " ", offset: 0, limit: 1) == [adam])
        #expect(ContactBook.page(all, query: "0", offset: 0, limit: 9) == [adam, zoe])
        #expect(ContactBook.page(all, query: nil, offset: 9, limit: 5).isEmpty)
    }

    @Test func aBackupGoesThroughEveryoneOnce() {
        let ids = (1...7).map { "c\($0)" }
        var after: Int64 = 0
        var saved: [Int64] = []
        var leftOut: UInt32 = 0
        while true {
            let page = ContactBook.fill(ids, after: after, limit: 3, isLate: { false }) { $0 == "c4" ? nil : Data($0.utf8) }
            saved += page.cards.map(\.id)
            leftOut += page.leftOut
            guard let next = page.next else { break }
            after = next
        }
        #expect(saved == [1, 2, 3, 5, 6, 7])
        #expect(leftOut == 1)
        // Late or not, a page gets at least one further.
        #expect(ContactBook.fill(ids, after: 0, limit: 3, isLate: { true }) { Data($0.utf8) }.next == 1)
    }

    @Test func aPhotoIsFoldedIntoItsCard() throws {
        let card = Data("BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Zoë\r\nEND:VCARD\r\n".utf8)
        let photo = Data([0xFF, 0xD8] + (0..<300).map { UInt8($0 % 251) })
        let text = try #require(String(data: ContactBook.withPhoto(card, photo), encoding: .utf8))
        #expect(text.hasPrefix("BEGIN:VCARD\r\n"))
        #expect(text.hasSuffix("END:VCARD\r\n"))
        let lines = text.components(separatedBy: "\r\n")
        #expect(lines.allSatisfy { $0.utf8.count <= 75 })
        let unfolded = text.replacingOccurrences(of: "\r\n ", with: "")
        #expect(unfolded.contains("PHOTO;ENCODING=b;TYPE=JPEG:\(photo.base64EncodedString())\r\n"))
    }
}
