// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreGraphics
import Foundation
import UIKit

/// Puts scanned pages into one PDF. One page is in memory at a time, and each goes in as a
/// JPEG: a scan of ten pages stays at a few megabytes.
enum ScanDocument {
    enum Failure: Error { case notWritten }

    static let quality: CGFloat = 0.7
    /// The long side of A4 in points. A page keeps its own proportions.
    static let longSide: CGFloat = 842

    /// Writes `count` pages to `url`. `page` gives each one, turned upright.
    static func write(count: Int, to url: URL, title: String, page: (Int) -> CGImage?) throws {
        guard count > 0, let consumer = CGDataConsumer(url: url as CFURL) else { throw Failure.notWritten }
        let info = [kCGPDFContextTitle: title, kCGPDFContextCreator: "NectarLink"] as CFDictionary
        guard let context = CGContext(consumer: consumer, mediaBox: nil, info) else { throw Failure.notWritten }
        for number in 0..<count {
            let isDrawn = autoreleasepool { () -> Bool in
                guard let image = page(number) else { return false }
                var box = CGRect(origin: .zero, size: size(width: image.width, height: image.height))
                context.beginPage(mediaBox: &box)
                context.draw(compressed(image) ?? image, in: box)
                context.endPage()
                return true
            }
            guard isDrawn else {
                context.closePDF()
                try? FileManager.default.removeItem(at: url)
                throw Failure.notWritten
            }
        }
        context.closePDF()
        // The PDF writer doesn't say when the iPhone is full; the file does.
        guard let document = CGPDFDocument(url as CFURL), document.numberOfPages == count else {
            try? FileManager.default.removeItem(at: url)
            throw Failure.notWritten
        }
    }

    static func size(width: Int, height: Int) -> CGSize {
        guard width > 0, height > 0 else { return CGSize(width: longSide, height: longSide) }
        let scale = longSide / CGFloat(max(width, height))
        return CGSize(width: CGFloat(width) * scale, height: CGFloat(height) * scale)
    }

    /// An image that still is its JPEG: a PDF takes those bytes as they are.
    private static func compressed(_ image: CGImage) -> CGImage? {
        guard
            let data = UIImage(cgImage: image).jpegData(compressionQuality: quality),
            let provider = CGDataProvider(data: data as CFData)
        else { return nil }
        return CGImage(jpegDataProviderSource: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent)
    }

    /// `Scan 2026-12-24 at 01.15`: sorts by time, and any PC can store it.
    static func name(at date: Date = .now, in zone: TimeZone = .current) -> String {
        let time = time(at: date, in: zone)
        return String(localized: "scan.name", defaultValue: "Scan \(time)", comment: "The name of a new scan: Scan 2026-12-24 01.15")
    }

    /// `2026-12-24 01.15`.
    static func time(at date: Date, in zone: TimeZone) -> String {
        let format = Date.VerbatimFormatStyle(
            format: "\(year: .defaultDigits)-\(month: .twoDigits)-\(day: .twoDigits) \(hour: .twoDigits(clock: .twentyFourHour, hourCycle: .zeroBased)).\(minute: .twoDigits)",
            locale: Locale(identifier: "en_US_POSIX"), timeZone: zone, calendar: Calendar(identifier: .gregorian)
        )
        return date.formatted(format)
    }

    /// What the user typed, as a file name.
    static func fileName(_ typed: String, otherwise: String) -> String {
        let forbidden = CharacterSet(charactersIn: "/\\:*?\"<>|").union(.controlCharacters)
        var clean = typed.components(separatedBy: forbidden).joined(separator: "-").trimmingCharacters(in: .whitespaces)
        while clean.hasPrefix(".") { clean.removeFirst() }
        if clean.lowercased().hasSuffix(".pdf") { clean = String(clean.dropLast(4)) }
        while clean.utf8.count > 200 { clean.removeLast() }
        clean = clean.trimmingCharacters(in: .whitespaces)
        return (clean.isEmpty ? otherwise : clean) + ".pdf"
    }
}
