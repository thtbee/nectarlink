// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Testing
import UIKit
@testable import NectarLink

/// The picture a PC gets, made from what Apple's camera hands over.
@Suite("Picture maker")
struct PictureMakerTests {
    private static func image(_ width: Int, _ height: Int, turned: UIImage.Orientation = .up) throws -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let plain = UIGraphicsImageRenderer(size: CGSize(width: width, height: height), format: format).image { context in
            UIColor.red.setFill()
            context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        }
        return UIImage(cgImage: try #require(plain.cgImage), scale: 1, orientation: turned)
    }

    @Test func aTurnedPhotoStandsUpright() throws {
        let made = try #require(PictureMaker.jpeg(Self.image(400, 300, turned: .right)))
        #expect(made.size.width == 300 && made.size.height == 400)
        let read = try #require(UIImage(data: made.data))
        #expect(read.imageOrientation == .up && read.size == CGSize(width: 300, height: 400))
        #expect(made.data.prefix(2) == Data([0xff, 0xd8]))
    }

    @Test func aLargeOneIsMadeToFit() throws {
        let image = try Self.image(1600, 1200)
        let whole = try #require(PictureMaker.jpeg(image))
        let fitted = try #require(PictureMaker.jpeg(image, limit: whole.data.count / 3))
        #expect(fitted.data.count <= whole.data.count / 3 && fitted.size.width < 1600)
        #expect(PictureMaker.jpeg(image, limit: 10) == nil)
        #expect(PictureMaker.jpeg(UIImage()) == nil)
    }

    @Test func aPhotoIsNamedByItsTime() throws {
        let zone = try #require(TimeZone(identifier: "UTC"))
        #expect(CaptureWords.photoName(at: Date(timeIntervalSince1970: 1_798_074_900), in: zone).hasSuffix("2026-12-24 01.15"))
        #expect(ScanDocument.name(at: Date(timeIntervalSince1970: 1_798_074_900), in: zone).hasSuffix("2026-12-24 01.15"))
    }
}
