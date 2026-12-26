// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation

/// Fingers on the PC's picture, as a state machine without UIKit: fingers go in, what the PC
/// should do comes out.
///
/// With `mode` `.touch` a finger touches the PC where it lands. With `.pointer` it drags the PC's
/// pointer as on a touchpad, taps click at the pointer, and holding still first holds the button.
/// In both, two fingers scroll the PC or pinch the picture (never the PC), a two-finger tap
/// right-clicks, and three fingers sideways go to the PC's next screen.
struct ScreenTracker: Sendable {
    enum Mode: String, Sendable {
        case touch, pointer
    }

    enum Swipe: Equatable, Sendable {
        /// How far the fingers are from where they started.
        case moved(Double)
        /// Let go, at this speed in points a second.
        case ended(Double, velocity: Double)
        case cancelled
    }

    enum Output: Equatable, Sendable {
        case input(RemoteInput)
        case swipe(Swipe)
        /// The held button took hold: worth a tap one feels.
        case held
    }

    /// Points a finger may wander and still be tapping.
    static let slop = 10.0
    /// A finger's press waits this long, so a second finger landing to scroll or zoom never clicks
    /// the PC first. Moving or lifting sends it at once.
    static let pressDelay: TimeInterval = 0.09
    /// How long a still finger holds before it drags with the button down.
    static let holdDelay: TimeInterval = 0.4
    static let tapTime: TimeInterval = 0.28
    /// A third finger counts when it lands this soon after the first.
    static let thirdFingerTime: TimeInterval = 0.25
    /// Finger travel for one notch of the wheel.
    static let pointsPerNotch = 16.0

    private(set) var mode = Mode.touch
    var picture = PictureMath(view: CGSize(width: 1, height: 1), aspect: 16.0 / 9)
    var speed = 1.0
    /// The PC has another screen to swipe to.
    var canSwipe = false
    /// Whether the PC takes input now: its picture shows and nothing covers it there.
    private(set) var isLive = false

    var zoom = PictureZoom()
    private(set) var pointer = ScreenPoint.middle
    /// The button is held down with the pointer.
    private(set) var isHolding = false

    private enum TwoFingers { case undecided, scroll, zoom }
    private enum ThreeFingers { case undecided, sideways, other }

    private struct Gesture {
        var start: CGPoint
        var startedAt: TimeInterval
        /// It began on the picture, with the PC taking input, and nothing has cut it off.
        var isLive: Bool
        var last: ScreenPoint
        var travel = 0.0
        var most = 1
        var isDown = false
        var isDragging = false
        var hadTwo = false
        var two = TwoFingers.undecided
        var twoStart: (spread: Double, middle: CGPoint) = (0, .zero)
        var three: ThreeFingers?
        var thirdCameLate = false
        var swiped = CGVector.zero
        var swipeSpeed = 0.0
        var lastMoveAt: TimeInterval = 0
        var scroll = CGVector.zero
        var didScroll = false
        var didZoom = false
    }

    private var fingers: [Int: CGPoint] = [:]
    /// The fingers in the order they landed: the first leads.
    private var order: [Int] = []
    private var gesture: Gesture?

    /// When `passed` wants to be called, for a press or a hold that waits for time to go by.
    var deadline: TimeInterval? {
        guard let gesture, gesture.isLive, !gesture.hadTwo, !gesture.isDown, !gesture.isDragging else { return nil }
        return gesture.startedAt + (mode == .touch ? Self.pressDelay : Self.holdDelay)
    }

    // MARK: Fingers

    mutating func began(_ samples: [TouchSample]) -> [Output] {
        var output: [Output] = []
        for sample in samples where fingers[sample.id] == nil {
            fingers[sample.id] = sample.position
            order.append(sample.id)
            if gesture == nil {
                let isOnPicture = picture.touchesPicture(sample.position, zoom)
                gesture = Gesture(
                    start: sample.position, startedAt: sample.time, isLive: isLive && (mode == .pointer || isOnPicture),
                    last: mode == .pointer ? pointer : picture.point(under: sample.position, zoom), lastMoveAt: sample.time
                )
            } else {
                output += added(at: sample.time)
            }
        }
        return output
    }

    /// Another finger landed.
    private mutating func added(at time: TimeInterval) -> [Output] {
        guard var g = gesture else { return [] }
        g.most = max(g.most, fingers.count)
        var output: [Output] = []
        if !g.hadTwo {
            g.hadTwo = true
            output += release(&g)
        }
        if fingers.count >= 3, g.three == nil, !g.thirdCameLate {
            if time - g.startedAt <= Self.thirdFingerTime, g.two == .undecided, !g.isDragging {
                g.three = .undecided
            } else {
                g.thirdCameLate = true
            }
        }
        g.twoStart = (spread, middle)
        gesture = g
        return output
    }

    mutating func moved(_ samples: [TouchSample]) -> [Output] {
        guard var g = gesture, let lead = order.first, let leadBefore = fingers[lead] else { return [] }
        let before = (spread: spread, middle: middle)
        let time = samples.map(\.time).max() ?? g.lastMoveAt
        for sample in samples where fingers[sample.id] != nil { fingers[sample.id] = sample.position }
        guard let leadNow = fingers[lead] else { return [] }
        var output: [Output] = []
        if g.three != nil {
            output = threeMoved(&g, by: CGVector(dx: middle.x - before.middle.x, dy: middle.y - before.middle.y), at: time)
        } else if fingers.count >= 2 {
            output = twoMoved(&g, from: before)
        } else if !g.hadTwo {
            let way = CGVector(dx: leadNow.x - leadBefore.x, dy: leadNow.y - leadBefore.y)
            g.travel += hypot(way.dx, way.dy)
            output = mode == .touch ? touchMoved(&g, to: leadNow) : pointerMoved(&g, by: way, to: leadNow)
        }
        g.lastMoveAt = time
        gesture = g
        return output
    }

    mutating func ended(_ ids: [Int], at time: TimeInterval) -> [Output] {
        for id in ids {
            fingers[id] = nil
            order.removeAll { $0 == id }
        }
        guard var g = gesture else { return [] }
        guard fingers.isEmpty else {
            // What the fingers that stay do is measured from here.
            g.twoStart = (spread, middle)
            gesture = g
            return []
        }
        gesture = nil
        return finish(&g, at: time)
    }

    /// The touch was taken away: a call came, or the view went.
    mutating func cancelled() -> [Output] {
        fingers = [:]
        order = []
        guard var g = gesture else { return [] }
        gesture = nil
        return release(&g) + (g.three == .sideways ? [.swipe(.cancelled)] : [])
    }

    /// Time went by with nothing moving. Call it at `deadline`.
    mutating func passed(_ time: TimeInterval) -> [Output] {
        guard let deadline, time >= deadline, var g = gesture else { return [] }
        defer { gesture = g }
        if mode == .touch { return press(&g) }
        guard g.travel <= Self.slop else { return [] }
        g.isDragging = true
        isHolding = true
        return press(&g) + [.held]
    }

    /// The PC stopped or started to take input. A press it holds lets go, and the touch under way
    /// sends nothing more, also once input is back.
    mutating func setLive(_ live: Bool) -> [Output] {
        guard live != isLive else { return [] }
        isLive = live
        guard !live, var g = gesture else { return [] }
        let output = release(&g)
        g.isLive = false
        gesture = g
        return output
    }

    /// Another screen or another way to control it: a whole picture, the pointer in its middle.
    mutating func startOver() -> [Output] {
        zoom = PictureZoom()
        pointer = .middle
        return cancelled()
    }

    mutating func setMode(_ next: Mode) -> [Output] {
        guard next != mode else { return [] }
        let output = cancelled()
        mode = next
        pointer = picture.visible(pointer, zoom)
        return output + (next == .pointer && isLive ? [move(pointer)] : [])
    }

    /// The view or the picture has another shape now.
    mutating func setPicture(_ next: PictureMath) {
        picture = next
        zoom = next.kept(zoom)
    }

    /// A click from a button: where the pointer is, or where the last touch was.
    func click(_ button: MouseButton) -> [Output] {
        guard isLive else { return [] }
        switch button {
        case .left: return [.input(.touch(.down, pointer)), .input(.touch(.up, pointer))]
        case .right, .middle: return [move(pointer), .input(.button(button, .click))]
        }
    }

    // MARK: One finger

    private mutating func touchMoved(_ g: inout Gesture, to finger: CGPoint) -> [Output] {
        guard g.isLive else { return [] }
        var output: [Output] = []
        if g.travel > Self.slop, !g.isDragging {
            // A drag starts where the finger went down.
            g.isDragging = true
            output += press(&g)
        }
        guard g.isDown else { return output }
        let point = picture.point(under: finger, zoom)
        guard abs(point.x - g.last.x) > 0.0005 || abs(point.y - g.last.y) > 0.0005 else { return output }
        g.last = point
        pointer = point
        return output + [move(point)]
    }

    private mutating func pointerMoved(_ g: inout Gesture, by way: CGVector, to finger: CGPoint) -> [Output] {
        var way = way
        if !g.isDragging {
            guard g.travel > Self.slop else { return [] }
            g.isDragging = true
            // What the finger went before it counted as moving.
            way = CGVector(dx: finger.x - g.start.x, dy: finger.y - g.start.y)
        }
        guard g.isLive else { return [] }
        pointer = picture.moved(pointer, by: way, zoom, speed: speed)
        g.last = pointer
        zoom = picture.following(pointer, zoom)
        return [move(pointer)]
    }

    // MARK: Two fingers

    private mutating func twoMoved(_ g: inout Gesture, from before: (spread: Double, middle: CGPoint)) -> [Output] {
        let (spread, middle) = (spread, middle)
        let way = CGVector(dx: middle.x - before.middle.x, dy: middle.y - before.middle.y)
        if g.two == .undecided {
            if abs(spread - g.twoStart.spread) > Self.slop {
                g.two = .zoom
            } else if hypot(middle.x - g.twoStart.middle.x, middle.y - g.twoStart.middle.y) > Self.slop {
                g.two = .scroll
            } else {
                return []
            }
        }
        switch g.two {
        case .undecided: return []
        case .zoom:
            g.didZoom = true
            zoom = picture.pinched(zoom, focus: before.middle, factor: before.spread > 1 ? spread / before.spread : 1, pan: way)
            guard mode == .pointer else { return [] }
            let next = picture.visible(pointer, zoom)
            guard next != pointer else { return [] }
            pointer = next
            return g.isLive ? [move(next)] : []
        case .scroll:
            // The page goes with the fingers: up with them is further down.
            g.scroll.dx -= way.dx / Self.pointsPerNotch
            g.scroll.dy -= way.dy / Self.pointsPerNotch
            guard abs(g.scroll.dx) > 0.05 || abs(g.scroll.dy) > 0.05 else { return [] }
            g.didScroll = true
            let notches = g.scroll
            g.scroll = .zero
            guard g.isLive else { return [] }
            return [.input(.scrollAt(g.last, dx: min(max(notches.dx, -10), 10), dy: min(max(notches.dy, -10), 10)))]
        }
    }

    // MARK: Three fingers

    private func threeMoved(_ g: inout Gesture, by way: CGVector, at time: TimeInterval) -> [Output] {
        g.swiped.dx += way.dx
        g.swiped.dy += way.dy
        let seconds = max(time - g.lastMoveAt, 0.001)
        g.swipeSpeed += 0.4 * (way.dx / seconds - g.swipeSpeed)
        if g.three == .undecided, hypot(g.swiped.dx, g.swiped.dy) > 2 * Self.slop {
            g.three = canSwipe && abs(g.swiped.dx) > 2 * abs(g.swiped.dy) ? .sideways : .other
        }
        return g.three == .sideways ? [.swipe(.moved(g.swiped.dx))] : []
    }

    // MARK: Pressing and letting go

    private mutating func finish(_ g: inout Gesture, at time: TimeInterval) -> [Output] {
        if g.three == .sideways { return [.swipe(.ended(g.swiped.dx, velocity: g.swipeSpeed))] }
        let isQuick = time - g.startedAt <= Self.tapTime
        if g.hadTwo {
            guard g.isLive, g.three == nil, g.most == 2, isQuick, !g.didScroll, !g.didZoom else { return [] }
            return [move(g.last), .input(.button(.right, .click))]
        }
        if mode == .touch {
            pointer = g.isLive ? g.last : pointer
            return press(&g) + release(&g)
        }
        if isHolding || g.isDown { return release(&g) }
        return isQuick && !g.isDragging ? press(&g) + release(&g) : []
    }

    private mutating func press(_ g: inout Gesture) -> [Output] {
        guard g.isLive, !g.isDown else { return [] }
        g.isDown = true
        return [.input(.touch(.down, g.last))]
    }

    private mutating func release(_ g: inout Gesture) -> [Output] {
        isHolding = false
        guard g.isDown else { return [] }
        g.isDown = false
        return [.input(.touch(.up, g.last))]
    }

    private func move(_ point: ScreenPoint) -> Output { .input(.touch(.move, point)) }

    // MARK: Several fingers

    private var middle: CGPoint {
        guard !fingers.isEmpty else { return .zero }
        let sum = fingers.values.reduce(CGPoint.zero) { CGPoint(x: $0.x + $1.x, y: $0.y + $1.y) }
        return CGPoint(x: sum.x / Double(fingers.count), y: sum.y / Double(fingers.count))
    }

    /// How far the fingers are from their middle, twice: for two, how far they're apart.
    private var spread: Double {
        let middle = middle
        guard fingers.count > 1 else { return 0 }
        return 2 * fingers.values.reduce(0) { $0 + hypot($1.x - middle.x, $1.y - middle.y) } / Double(fingers.count)
    }
}

/// Going to the PC's next screen with three fingers: when a swipe counts, and how the picture
/// follows it.
enum ScreenSwipe {
    /// Past this share of the picture's width it's a switch.
    static let share = 0.25
    /// So is a flick this fast, in points a second, over at least this far.
    static let flick = 500.0
    static let flickTravel = 48.0

    /// +1 for the next screen, to the left, -1 for the one before.
    private static func direction(_ way: Double) -> Int { way < 0 ? 1 : way > 0 ? -1 : 0 }

    /// The screen a swipe of `way` leads to from `index` of `count`, or nil past the ends.
    static func target(_ way: Double, from index: Int, of count: Int) -> Int? {
        let next = index + direction(way)
        return next != index && (0..<count).contains(next) ? next : nil
    }

    /// Where the picture is while the fingers are `way` along. Past the last screen it gives a
    /// little and stops.
    static func offset(_ way: Double, width: Double, from index: Int, of count: Int) -> Double {
        guard target(way, from: index, of: count) == nil else { return way }
        let most = max(width, 1) * 0.15
        return (way < 0 ? -1 : 1) * most * (1 - exp(-abs(way) * 0.3 / most))
    }

    /// The screen to go to when the fingers let go, or nil to stay.
    static func decided(_ way: Double, velocity: Double, width: Double, from index: Int, of count: Int) -> Int? {
        guard let target = target(way, from: index, of: count) else { return nil }
        let isFast = abs(velocity) > flick
        if isFast, (velocity < 0) != (way < 0) { return nil }
        return abs(way) >= width * share || (isFast && abs(way) >= flickTravel) ? target : nil
    }
}
