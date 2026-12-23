// SPDX-License-Identifier: GPL-3.0-or-later
import CoreGraphics
import Foundation
import ImageIO

/// How large the picture is that goes to the PC, and when it has to change.
enum MirrorShape {
    struct Size: Equatable, Hashable, Sendable {
        var width: Int
        var height: Int

        var turned: Size { Size(width: height, height: width) }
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

    /// Whether what's shown lies the other way than the picture it's in: the iPhone was
    /// turned, and iOS put it between two dark bars. `content` is the part with something in it.
    static func isTurned(content: CGRect, in picture: Size) -> Bool {
        guard content.width > 1, content.height > 1, picture.isValid else { return false }
        let shown = content.width / content.height
        let frame = CGFloat(picture.width) / CGFloat(picture.height)
        // A square is never turned, and neither is one that's only a little off.
        return (shown > 1.1 && frame < 0.95) || (shown < 0.9 && frame > 1.05)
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
