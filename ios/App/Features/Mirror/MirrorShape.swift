// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreGraphics
import Foundation
import ImageIO

/// How large the picture is that goes to the PC, and when it has to change.
enum MirrorShape {
    struct Size: Equatable, Hashable, Sendable {
        var width: Int
        var height: Int

        var isValid: Bool { width > 0 && height > 0 }
    }

    /// Video encoders take blocks of 16 pixels; any other size gets a dark edge on some PCs.
    static let step = 16
    static let smallest = 160

    /// `pixels` scaled so that its longer side is at most `limit`, in the same shape, never
    /// larger than it is.
    static func fit(_ pixels: Size, limit: Int) -> Size {
        guard pixels.isValid else { return Size(width: smallest, height: smallest) }
        let long = Double(max(pixels.width, pixels.height))
        let scale = limit > 0 ? min(1, Double(max(limit, smallest)) / long) : 1
        // The bit on top: 1600 can come out as 1599.9999, and would lose a whole block.
        func side(_ value: Int) -> Int { max(step, Int((Double(value) * scale / Double(step) + 0.001).rounded(.down)) * step) }
        return Size(width: side(pixels.width), height: side(pixels.height))
    }

    /// The part of a captured picture with something in it, in pixels, when there are dark bars
    /// around it: the iPhone was turned while it went on. Nothing when it fills the picture.
    ///
    /// iOS says where it is in points for some captures and in pixels for others. What is shown
    /// always reaches from one edge to the other in one direction, and only one of the two does.
    static func content(_ rect: CGRect, scale: Double, in picture: Size) -> CGRect? {
        guard picture.isValid, scale > 0, rect.width > 1, rect.height > 1 else { return nil }
        let width = CGFloat(picture.width), height = CGFloat(picture.height)
        func fits(_ place: CGRect) -> Bool {
            let inside = place.minX > -2 && place.minY > -2 && place.maxX < width + 2 && place.maxY < height + 2
            return inside && (place.width > width * 0.98 || place.height > height * 0.98)
        }
        let pixels = rect.applying(CGAffineTransform(scaleX: scale, y: scale))
        guard let place = [pixels, rect].first(where: fits) else { return nil }
        if place.width > width * 0.98, place.height > height * 0.98 { return nil }
        return place.intersection(CGRect(x: 0, y: 0, width: width, height: height))
    }

    /// How far a picture has to be turned to stand upright, clockwise in degrees, for the
    /// orientation iOS gives with it. A mirrored one doesn't come from a screen.
    static func turn(for orientation: CGImagePropertyOrientation) -> Int {
        switch orientation {
        case .up, .upMirrored: 0
        case .right, .rightMirrored: 90
        case .down, .downMirrored: 180
        case .left, .leftMirrored: 270
        }
    }
}

/// Asks for a whole picture at most every half second. While the network is behind, each
/// picture comes back asking for one, and a whole one each time would only make it slower.
struct KeyframeAsks: Equatable, Sendable {
    static let interval: Duration = .milliseconds(500)
    private var last: ContinuousClock.Instant?

    /// Whether to ask now. Counts it if so.
    mutating func take(at now: ContinuousClock.Instant = .now) -> Bool {
        if let last, last.duration(to: now) < Self.interval { return false }
        last = now
        return true
    }
}
