// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreGraphics
import Foundation

/// What the webcam sends: which camera, how large and how many pictures a second.
struct WebcamChoice: Equatable, Sendable {
    enum Side: String, Sendable, CaseIterable { case back, front }

    /// By its short side. Always sixteen to nine, as apps on a PC want a webcam.
    enum Size: Int, Sendable, CaseIterable, Comparable {
        case p720 = 720, p1080 = 1080, p2160 = 2160

        var width: Int { rawValue * 16 / 9 }
        var height: Int { rawValue }

        static func < (a: Size, b: Size) -> Bool { a.rawValue < b.rawValue }

        /// The nearest there is to what a PC asked for, never larger. The smallest for less.
        init(height: Int) {
            self = Self.allCases.last { $0.rawValue <= height } ?? .p720
        }
    }

    var side: Side = .back
    var size: Size = .p1080
    var fps = 30

    init(side: Side = .back, size: Size = .p1080, fps: Int = 30) {
        self.side = side
        self.size = size
        self.fps = fps
    }

    /// From a PC's request. It may name either side of the picture first.
    init(camera: String, width: Int, height: Int, fps: Int) {
        side = camera == "front" ? .front : .back
        size = Size(height: min(width, height))
        // A newer PC may ask for more than any camera has, and a broken one for nothing.
        self.fps = min(max(fps, 15), 60)
    }

    /// Bits a second. The same for both codecs, as the protocol says.
    static func bitrate(_ size: Size) -> Int {
        switch size {
        case .p2160: 20_000_000
        case .p1080: 8_000_000
        case .p720: 4_000_000
        }
    }
}

/// What an iPhone that gets warm still sends. A webcam runs for hours: a smaller picture is
/// better than iOS closing the camera in the middle of a call.
enum WebcamHeat: Int, Comparable, Sendable {
    case cool, warm, hot

    static func < (a: Self, b: Self) -> Bool { a.rawValue < b.rawValue }

    init(_ state: ProcessInfo.ThermalState) {
        switch state {
        case .nominal, .fair: self = .cool
        case .serious: self = .warm
        case .critical: self = .hot
        @unknown default: self = .warm
        }
    }

    func eased(_ choice: WebcamChoice) -> WebcamChoice {
        var choice = choice
        switch self {
        case .cool: break
        case .warm:
            choice.size = min(choice.size, .p1080)
            choice.fps = min(choice.fps, 24)
        case .hot:
            choice.size = .p720
            choice.fps = min(choice.fps, 15)
        }
        return choice
    }
}

/// Going down is at once. Going up again waits, or the picture would change its size every
/// few minutes: smaller, cooler, larger, warmer.
struct WebcamCooling: Equatable, Sendable {
    static let wait: Duration = .seconds(180)

    private(set) var heat = WebcamHeat.cool
    private var coolerSince: ContinuousClock.Instant?

    init(heat: WebcamHeat = .cool) { self.heat = heat }

    /// Whether what's sent has to change. `now` comes in, so a test needn't wait.
    mutating func felt(_ new: WebcamHeat, at now: ContinuousClock.Instant = .now) -> Bool {
        guard new != heat else {
            coolerSince = nil
            return false
        }
        if new < heat {
            guard let since = coolerSince else {
                coolerSince = now
                return false
            }
            guard since.duration(to: now) >= Self.wait else { return false }
        }
        heat = new
        coolerSince = nil
        return true
    }
}

/// Where the camera's picture sits in the frame that's sent. The frame always lies: held
/// upright, the iPhone's picture stands in its middle with dark bars beside it, and the PC is
/// told where it is, to turn or cut it as it likes.
struct WebcamFrame: Equatable, Sendable {
    var width: Int
    var height: Int
    var picture: CGRect

    var isFilled: Bool { Int(picture.width) >= width && Int(picture.height) >= height }

    init(size: WebcamChoice.Size, sourceWidth: Int, sourceHeight: Int) {
        width = size.width
        height = size.height
        guard sourceWidth > 0, sourceHeight > 0 else {
            picture = CGRect(x: 0, y: 0, width: width, height: height)
            return
        }
        let scale = min(Double(width) / Double(sourceWidth), Double(height) / Double(sourceHeight))
        // Colours are kept for two pixels at a time, so an odd edge would mix with the bar.
        func side(_ value: Int, _ most: Int) -> Int { min(most, Int((Double(value) * scale / 2 + 0.001).rounded(.down)) * 2) }
        let shown = (side(sourceWidth, width), side(sourceHeight, height))
        func start(_ whole: Int, _ part: Int) -> Int { ((whole - part) / 2 + 1) / 2 * 2 }
        picture = CGRect(
            x: min(start(width, shown.0), width - shown.0), y: min(start(height, shown.1), height - shown.1),
            width: shown.0, height: shown.1
        )
    }
}

/// Zoom as people read it: 1 is the main camera, whatever lens iOS counts from.
struct WebcamZoom: Equatable, Sendable {
    /// What the main camera's 1 is in iOS's own count: 2 on an iPhone that also has a wider lens.
    var base: Double = 1
    var least: Double = 1
    var most: Double = 1

    static let largest = 10.0

    init(base: Double = 1, least: Double = 1, most: Double = 1) {
        self.base = base > 0 ? base : 1
        self.least = least
        self.most = max(least, most)
    }

    /// From what a camera says of itself, in iOS's count, and what one there is on its display.
    init(least: Double, most: Double, multiplier: Double) {
        let multiplier = multiplier > 0 ? multiplier : 1
        self.init(base: 1 / multiplier, least: least * multiplier, most: min(most * multiplier, Self.largest))
    }

    var canZoom: Bool { most > least + 0.05 }

    func within(_ zoom: Double) -> Double { min(max(zoom, least), most) }

    /// The same zoom in iOS's count.
    func factor(for zoom: Double) -> Double { within(zoom) * base }

    /// The steps worth a button.
    var steps: [Double] {
        [0.5, 1, 2, 4].filter { $0 >= least - 0.01 && $0 <= most + 0.01 }
    }
}

/// One of a camera's formats, without iOS's own type, so the choice can be tested.
struct WebcamFormat: Equatable, Sendable {
    var index: Int
    var width: Int
    var height: Int
    var mostFPS: Double
    /// Eight bits a colour, in the range video uses: what the encoder takes as it is.
    var isPlain: Bool
    /// The camera joins pixels in it. Sharper formats cost more heat.
    var isBinned: Bool

    /// The best for a choice: the right size, fast enough, and the coolest of those.
    static func best(for choice: WebcamChoice, from formats: [WebcamFormat]) -> WebcamFormat? {
        let right = formats.filter { $0.isPlain && $0.width == choice.size.width && $0.height == choice.size.height }
        let fast = right.filter { $0.mostFPS + 0.01 >= Double(choice.fps) }
        // Fast enough and no more: a format for slow motion has a worse picture.
        if let best = fast.min(by: { ($0.mostFPS, $0.isBinned ? 1 : 0, $0.index) < ($1.mostFPS, $1.isBinned ? 1 : 0, $1.index) }) { return best }
        return right.max { $0.mostFPS < $1.mostFPS }
    }

    static func largest(of formats: [WebcamFormat]) -> WebcamChoice.Size {
        WebcamChoice.Size.allCases.last { size in best(for: WebcamChoice(size: size), from: formats) != nil } ?? .p720
    }
}
