// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// Turns how the iPhone is turned (radians a second around its axes) into steps of the PC's
/// pointer: a dead zone against a trembling hand, smoothing, and the speed of the hand.
struct AirMouseFilter: Sendable {
    /// Radians a second that count as holding still.
    static let deadZone = 0.04
    static let smoothing = 0.35
    static let pixelsPerRadian = 1800.0

    private var smoothX = 0.0
    private var smoothY = 0.0
    private var lastTime: TimeInterval?

    /// The step for a reading at `time`. Turning to the right and tilting down are positive.
    mutating func step(x: Double, y: Double, z: Double, at time: TimeInterval, sensitivity: Double) -> (dx: Double, dy: Double) {
        guard x.isFinite, y.isFinite, z.isFinite, time.isFinite else { return (0, 0) }
        let passed = lastTime.map { time - $0 } ?? 0
        lastTime = time
        let seconds = passed > 0 ? min(max(passed, 0.001), 0.1) : 0.02
        // Held flat, turning right goes around -z; held upright, around -y.
        let (rawX, rawY) = Self.beyondDeadZone(-(z + y), -x)
        smoothX += Self.smoothing * (rawX - smoothX)
        smoothY += Self.smoothing * (rawY - smoothY)
        if rawX == 0, rawY == 0, hypot(smoothX, smoothY) < 0.005 {
            smoothX = 0
            smoothY = 0
            return (0, 0)
        }
        let scale = seconds * Self.pixelsPerRadian * min(max(sensitivity, 0.1), 5)
        return (smoothX * scale, smoothY * scale)
    }

    mutating func reset() { self = AirMouseFilter() }

    /// Nothing within the zone, and from its edge on it starts at zero again.
    static func beyondDeadZone(_ x: Double, _ y: Double) -> (Double, Double) {
        let size = hypot(x, y)
        guard size > deadZone else { return (0, 0) }
        let factor = (size - deadZone) / size
        return (x * factor, y * factor)
    }
}

/// The fingers on the air mouse's pad: one holds it to aim, a tap clicks, two scroll and
/// right-click. While two are down the pointer holds still.
struct AirPadTracker: Sendable {
    enum Output: Equatable, Sendable {
        case click(MouseButton)
        case scroll(dx: Double, dy: Double)
    }

    private var fingers: [Int: CGPoint] = [:]
    private var downTime: TimeInterval = 0
    private var maxFingers = 0
    private var moved = 0.0
    private var twoMoved = 0.0
    private var hasScrolled = false
    private var scrollX = 0.0
    private var scrollY = 0.0

    /// One finger holds the pad, so the iPhone's movement moves the pointer.
    var isHeld: Bool { fingers.count == 1 && !hasScrolled }
    /// More than one finger: the pointer holds still, also when it's kept aiming.
    var isPaused: Bool { fingers.count > 1 || (hasScrolled && !fingers.isEmpty) }

    mutating func began(_ touches: [TouchSample]) {
        if fingers.isEmpty, let first = touches.first {
            self = AirPadTracker()
            downTime = first.time
        }
        for touch in touches { fingers[touch.id] = touch.position }
        maxFingers = max(maxFingers, fingers.count)
    }

    mutating func moved(_ touches: [TouchSample]) -> [Output] {
        var dx = 0.0
        var dy = 0.0
        for touch in touches {
            guard let before = fingers[touch.id] else { continue }
            let step = CGPoint(x: touch.position.x - before.x, y: touch.position.y - before.y)
            moved += hypot(step.x, step.y)
            dx += step.x
            dy += step.y
            fingers[touch.id] = touch.position
        }
        guard fingers.count > 1 else { return [] }
        dx /= Double(fingers.count)
        dy /= Double(fingers.count)
        twoMoved += hypot(dx, dy)
        if twoMoved > TouchpadTracker.tapSlop { hasScrolled = true }
        guard hasScrolled else { return [] }
        scrollX += dx * TouchpadTracker.referencePixelsPerPoint
        scrollY += dy * TouchpadTracker.referencePixelsPerPoint
        guard abs(scrollX) >= 18 || abs(scrollY) >= 18 else { return [] }
        let out = Output.scroll(dx: -scrollX / 48, dy: -scrollY / 36)
        scrollX = 0
        scrollY = 0
        return [out]
    }

    mutating func ended(_ ids: [Int], at time: TimeInterval) -> [Output] {
        let before = fingers.count
        for id in ids { fingers[id] = nil }
        guard before > 0, fingers.isEmpty else { return [] }
        guard !hasScrolled, time - downTime <= TouchpadTracker.tapTime, moved <= TouchpadTracker.tapSlop * 1.5 else { return [] }
        return switch maxFingers {
        case 1: [.click(.left)]
        case 2: [.click(.right)]
        default: []
        }
    }

    mutating func cancelled() { self = AirPadTracker() }
}

/// Sentences said one after the other, as text for a field on the PC: without line breaks, and
/// with one space between them.
struct UtteranceJoiner: Sendable {
    private var hasTyped = false

    mutating func next(_ said: String) -> String {
        let clean = Self.clean(said)
        guard !clean.isEmpty else { return "" }
        defer { hasTyped = true }
        return hasTyped ? " \(clean)" : clean
    }

    /// Something else was typed, or a new line begun: the next sentence starts without a space.
    mutating func reset() { hasTyped = false }

    static func clean(_ text: String) -> String {
        text.split { $0.isWhitespace || $0.unicodeScalars.allSatisfy { $0.properties.generalCategory == .control } }
            .joined(separator: " ")
    }
}
