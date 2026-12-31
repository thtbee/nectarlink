// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// A touchpad gesture a PC with `input.gestures` knows, by its name on the wire.
enum PCGesture: String, Sendable {
    case search
    case notifications
    case taskView = "task_view"
    case showDesktop = "show_desktop"
    case switcherNext = "switcher_next"
    case switcherPrevious = "switcher_previous"
    case switcherDone = "switcher_done"
    case desktopNext = "desktop_next"
    case desktopPrevious = "desktop_previous"
    case zoomIn = "zoom_in"
    case zoomOut = "zoom_out"
}

enum MouseButton: String, Sendable {
    case left, right, middle
}

enum ButtonAction: String, Sendable {
    case down, up, click
}

/// Where one finger is, and when.
struct TouchSample: Equatable, Sendable {
    var id: Int
    var position: CGPoint
    /// Seconds since the phone started, as `UITouch.timestamp` gives it.
    var time: TimeInterval
}

/// How far the pointer goes for how fast the finger moves, like a laptop's touchpad: slow
/// moves land on small targets, quick ones cross the screen. Speed is smoothed so the pointer
/// never lurches when a frame arrives late.
struct TouchpadBallistics: Sendable {
    private var speed: Double = -1

    /// The multiplier for a move of `distance` reference pixels over `milliseconds`.
    mutating func gain(distance: Double, milliseconds: Double) -> Double {
        let instant = distance / max(milliseconds, 4)
        speed = speed < 0 ? instant : speed + 0.35 * (instant - speed)
        let t = min(max((speed - Self.slow) / (Self.fast - Self.slow), 0), 1)
        return Self.slowGain + (Self.fastGain - Self.slowGain) * (t * t * (3 - 2 * t))
    }

    /// Reference pixels a millisecond.
    private static let slow = 0.4
    private static let fast = 6.0
    private static let slowGain = 0.75
    private static let fastGain = 2.6
}

/// A laptop touchpad, as a state machine without UIKit: fingers go in, what the PC should do
/// comes out.
///
/// One finger moves the pointer, a tap clicks, tap then drag holds the button, two fingers
/// scroll and a two-finger tap right-clicks. With `gestures` (the PC offers `input.gestures`)
/// it does what a Windows precision touchpad does too: two fingers pinch to zoom; three fingers
/// up open Task View, down show the desktop, sideways go through the app switcher (the app
/// picked comes up when they lift) and a three-finger tap opens Search; four fingers up and
/// down do the same, sideways switch virtual desktops, and a four-finger tap opens
/// notifications.
struct TouchpadTracker: Sendable {
    enum Output: Equatable, Sendable {
        case move(dx: Double, dy: Double)
        /// Wheel notches: down and right are positive.
        case scroll(dx: Double, dy: Double)
        case button(MouseButton, ButtonAction)
        case gesture(PCGesture)
    }

    /// Pixels of the screen the speeds were tuned at, for one point. The same numbers as the
    /// Android app, so the pointer moves the same for the same finger on both.
    static let referencePixelsPerPoint = 2.625
    /// Points a finger may wander and still be tapping.
    static let tapSlop = 8.0
    static let tapTime: TimeInterval = 0.24
    static let doubleTapWindow: TimeInterval = 0.26

    /// How far three or four fingers travel before a swipe counts, in reference pixels.
    private static let swipe = 60.0
    /// How far three fingers travel sideways to move the app switcher one app on.
    private static let switcherStep = 90.0
    /// How much two fingers spread or close for one zoom step.
    private static let zoomStep = 40.0
    private static let scrollStep = 18.0
    private static let notchWidth = 48.0
    private static let notchHeight = 36.0

    var sensitivity = 1.0
    /// Read when the first finger lands, so a gesture never changes its rules midway.
    var gestures = false

    /// Whether the PC's left button is held down.
    private(set) var isDragging = false
    /// The finger the mark on the pad follows.
    var touchPoint: CGPoint? { order.first.flatMap { fingers[$0]?.position } }
    var fingerCount: Int { fingers.count }

    private var fingers: [Int: TouchSample] = [:]
    private var order: [Int] = []
    private var lastTapTime = -TimeInterval.infinity

    // The gesture under way, from the first finger down to the last one up.
    private var downTime: TimeInterval = 0
    private var maxFingers = 0
    private var moved = 0.0
    private var ballistics = TouchpadBallistics()
    private var mayDrag = false
    private var usesGestures = false
    private var scrollX = 0.0
    private var scrollY = 0.0
    private var twoFingers = TwoFingers.undecided
    private var twoMoved = 0.0
    private var spreadAtStart: Double?
    private var lastSpread = 0.0
    private var zoom = 0.0
    private var swipeX = 0.0
    private var swipeY = 0.0
    private var hasSwiped = false
    private var switcherOpen = false
    private var switcher = 0.0

    private enum TwoFingers { case undecided, scroll, pinch }

    init(sensitivity: Double = 1, gestures: Bool = false) {
        self.sensitivity = sensitivity
        self.gestures = gestures
    }

    mutating func began(_ touches: [TouchSample]) -> [Output] {
        guard let first = touches.first else { return [] }
        var out: [Output] = []
        if fingers.isEmpty { start(at: first.time) }
        for touch in touches where fingers[touch.id] == nil {
            fingers[touch.id] = touch
            order.append(touch.id)
        }
        if fingers.count > maxFingers {
            maxFingers = fingers.count
            if maxFingers > 1 {
                // A second finger ends a drag: what it held is let go.
                if isDragging {
                    isDragging = false
                    out.append(.button(.left, .up))
                }
                mayDrag = false
            }
        }
        fingersChanged()
        return out
    }

    mutating func moved(_ touches: [TouchSample]) -> [Output] {
        guard !fingers.isEmpty else { return [] }
        var dx = 0.0
        var dy = 0.0
        var milliseconds = 0.0
        for touch in touches {
            guard let before = fingers[touch.id] else { continue }
            dx += touch.position.x - before.position.x
            dy += touch.position.y - before.position.y
            milliseconds = max(milliseconds, (touch.time - before.time) * 1000)
            fingers[touch.id] = touch
        }
        let count = Double(fingers.count)
        dx /= count
        dy /= count
        let distance = hypot(dx, dy)
        moved += distance
        if fingers.count == 1 {
            // One finger left over from a scroll or a swipe moves nothing.
            return maxFingers == 1 ? pointer(dx: dx, dy: dy, distance: distance, milliseconds: milliseconds) : []
        }
        let refX = dx * Self.referencePixelsPerPoint
        let refY = dy * Self.referencePixelsPerPoint
        if usesGestures, maxFingers >= 3 { return multiFinger(refX, refY) }
        if usesGestures, fingers.count == 2 {
            switch pinch(distance * Self.referencePixelsPerPoint) {
            case .undecided: return []
            case .pinch: return zoomSteps()
            case .scroll: break
            }
        }
        return scroll(refX, refY)
    }

    /// `time` is when they lifted.
    mutating func ended(_ ids: [Int], at time: TimeInterval) -> [Output] {
        let before = fingers.count
        remove(ids)
        guard before > 0 else { return [] }
        guard fingers.isEmpty else {
            fingersChanged()
            return []
        }
        var out: [Output] = []
        if switcherOpen { out.append(.gesture(.switcherDone)) }
        if isDragging {
            isDragging = false
            out.append(.button(.left, .up))
            lastTapTime = -.infinity
            return out
        }
        guard time - downTime <= Self.tapTime, moved <= Self.tapSlop * 1.5 else {
            lastTapTime = -.infinity
            return out
        }
        lastTapTime = maxFingers == 1 ? time : -.infinity
        switch maxFingers {
        case 1: out.append(.button(.left, .click))
        case 2: out.append(.button(.right, .click))
        case 3 where usesGestures: out.append(.gesture(.search))
        case 4... where usesGestures: out.append(.gesture(.notifications))
        default: break
        }
        return out
    }

    /// iOS took the touches away (Control Center, a call), or the screen goes: whatever is held
    /// on the PC is let go.
    mutating func cancelled() -> [Output] {
        var out: [Output] = []
        if switcherOpen { out.append(.gesture(.switcherDone)) }
        if isDragging { out.append(.button(.left, .up)) }
        fingers.removeAll()
        order.removeAll()
        isDragging = false
        switcherOpen = false
        lastTapTime = -.infinity
        return out
    }

    // MARK: - Parts of a gesture

    private mutating func start(at time: TimeInterval) {
        downTime = time
        maxFingers = 0
        moved = 0
        ballistics = TouchpadBallistics()
        mayDrag = time - lastTapTime <= Self.doubleTapWindow
        isDragging = false
        usesGestures = gestures
        scrollX = 0
        scrollY = 0
        twoFingers = .undecided
        twoMoved = 0
        spreadAtStart = nil
        lastSpread = 0
        zoom = 0
        swipeX = 0
        swipeY = 0
        hasSwiped = false
        switcherOpen = false
        switcher = 0
    }

    private mutating func remove(_ ids: [Int]) {
        for id in ids { fingers[id] = nil }
        order.removeAll { fingers[$0] == nil }
    }

    /// Other fingers are spread differently: that isn't a pinch.
    private mutating func fingersChanged() {
        lastSpread = spread
        if twoFingers == .undecided { spreadAtStart = fingers.count == 2 ? lastSpread : nil }
    }

    private mutating func pointer(dx: Double, dy: Double, distance: Double, milliseconds: Double) -> [Output] {
        guard distance > 0 else { return [] }
        var out: [Output] = []
        if mayDrag, !isDragging, moved > Self.tapSlop * 0.6 {
            isDragging = true
            out.append(.button(.left, .down))
        }
        let scale = Self.referencePixelsPerPoint
        let gain = ballistics.gain(distance: distance * scale, milliseconds: milliseconds) * scale * sensitivity
        out.append(.move(dx: dx * gain, dy: dy * gain))
        return out
    }

    private mutating func scroll(_ dx: Double, _ dy: Double) -> [Output] {
        scrollX += dx
        scrollY += dy
        guard abs(scrollX) >= Self.scrollStep || abs(scrollY) >= Self.scrollStep else { return [] }
        // The page follows the fingers, as on the phone.
        let out = Output.scroll(dx: -scrollX / Self.notchWidth, dy: -scrollY / Self.notchHeight)
        scrollX = 0
        scrollY = 0
        return [out]
    }

    /// Three or four fingers: one swipe each, or the app switcher. They never scroll.
    private mutating func multiFinger(_ dx: Double, _ dy: Double) -> [Output] {
        swipeX += dx
        swipeY += dy
        if switcherOpen {
            var out: [Output] = []
            switcher += dx
            while switcher >= Self.switcherStep {
                out.append(.gesture(.switcherNext))
                switcher -= Self.switcherStep
            }
            while switcher <= -Self.switcherStep {
                out.append(.gesture(.switcherPrevious))
                switcher += Self.switcherStep
            }
            return out
        }
        guard !hasSwiped else { return [] }
        if abs(swipeY) >= Self.swipe, abs(swipeY) > abs(swipeX) {
            hasSwiped = true
            return [.gesture(swipeY < 0 ? .taskView : .showDesktop)]
        }
        guard abs(swipeX) >= Self.swipe else { return [] }
        if maxFingers >= 4 {
            // The desktops follow the fingers, as on a touchpad.
            hasSwiped = true
            return [.gesture(swipeX < 0 ? .desktopNext : .desktopPrevious)]
        }
        switcherOpen = true
        switcher = 0
        return [.gesture(swipeX > 0 ? .switcherNext : .switcherPrevious)]
    }

    /// The mean distance of the fingers from their middle, in reference pixels.
    private var spread: Double {
        guard fingers.count > 1 else { return 0 }
        let points = fingers.values.map(\.position)
        let count = Double(points.count)
        let x = points.reduce(0) { $0 + $1.x } / count
        let y = points.reduce(0) { $0 + $1.y } / count
        return points.reduce(0) { $0 + hypot($1.x - x, $1.y - y) } / count * Self.referencePixelsPerPoint
    }

    /// Decides whether two fingers scroll or pinch, once they moved far enough to tell.
    private mutating func pinch(_ distance: Double) -> TwoFingers {
        let now = spread
        twoMoved += distance
        if twoFingers == .undecided {
            let slop = Self.tapSlop * Self.referencePixelsPerPoint
            if abs(now - (spreadAtStart ?? now)) > slop * 1.5 {
                twoFingers = .pinch
            } else if twoMoved > slop {
                twoFingers = .scroll
            }
        }
        if twoFingers == .pinch { zoom += now - lastSpread }
        lastSpread = now
        return twoFingers
    }

    private mutating func zoomSteps() -> [Output] {
        var out: [Output] = []
        while zoom >= Self.zoomStep {
            out.append(.gesture(.zoomIn))
            zoom -= Self.zoomStep
        }
        while zoom <= -Self.zoomStep {
            out.append(.gesture(.zoomOut))
            zoom += Self.zoomStep
        }
        return out
    }
}

/// The scroll strip beside the pad: a drag down scrolls up, like two fingers do.
struct ScrollStrip: Sendable {
    private static let notch = 36.0
    private var travel = 0.0

    /// Wheel notches for a drag of `points` more, or nil until a notch's worth has built up.
    mutating func drag(points: Double) -> Double? {
        travel += points * TouchpadTracker.referencePixelsPerPoint
        guard abs(travel) >= Self.notch else { return nil }
        defer { travel = 0 }
        return -travel / Self.notch
    }
}
