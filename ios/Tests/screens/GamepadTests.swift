// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation
import Testing

@testable import NectarLink

@Suite("Gamepad")
struct GamepadTests {
    private let layout = PadLayout(CGSize(width: 800, height: 380))

    private func touch(_ id: Int, _ x: Double, _ y: Double, at time: TimeInterval = 0) -> TouchSample {
        TouchSample(id: id, position: CGPoint(x: x, y: y), time: time)
    }

    @Test("a stick has a dead zone, starts at zero after it, and stops at its rim")
    func stick() {
        #expect(PadMath.stick(x: 0.05, y: 0.05).isCentred)
        #expect(PadMath.stick(x: 1, y: 0) == .init(x: 32767, y: 0))
        #expect(PadMath.stick(x: 0, y: -5) == .init(x: 0, y: -32767))
        let small = PadMath.stick(x: 0.1, y: 0)
        #expect(small.x > 0 && small.x < 1_000)
        #expect(PadMath.stick(x: .nan, y: 1).isCentred)
    }

    private struct Thumb {
        let dx: Double
        let dy: Double
        let presses: PadState.Buttons
    }

    @Test("the d-pad presses two directions between them")
    func cross() {
        let thumbs = [
            Thumb(dx: 10, dy: 0, presses: .right), Thumb(dx: 0, dy: -10, presses: .up), Thumb(dx: -10, dy: 0, presses: .left),
            Thumb(dx: 0, dy: 10, presses: .down), Thumb(dx: 10, dy: -10, presses: [.right, .up]),
            Thumb(dx: -10, dy: 10, presses: [.left, .down]), Thumb(dx: 1, dy: 1, presses: []),
        ]
        for thumb in thumbs {
            #expect(PadMath.cross(dx: thumb.dx, dy: thumb.dy, deadZone: 4) == thumb.presses, "\(thumb.dx), \(thumb.dy)")
        }
    }

    @Test("triggers rest at zero")
    func trigger() {
        #expect(PadMath.trigger(0.01) == 0 && PadMath.trigger(1) == 255 && PadMath.trigger(2) == 255 && PadMath.trigger(.nan) == 0)
    }

    @Test("two thumbs work at once: a stick on the left, A on the right")
    func twoThumbs() throws {
        var touches = PadTouches(layout)
        let a = try #require(layout.faces.first { $0.name == "A" }?.at)
        touches.began([touch(1, 100, 200)])
        touches.began([touch(2, a.x, a.y)])
        touches.moved([touch(1, 100 + layout.stickRadius, 200)])
        #expect(touches.state.left == .init(x: 32767, y: 0))
        #expect(touches.state.buttons == .a)
        #expect(touches.sticks.count == 1)
        touches.ended([touch(1, 100, 200)])
        #expect(touches.state == PadState(buttons: .a))
        touches.letGo()
        #expect(touches.state == PadState())
    }

    @Test("a thumb slides from one button to the next, and off them")
    func slides() throws {
        var touches = PadTouches(layout)
        let a = try #require(layout.faces.first { $0.name == "A" }?.at), b = try #require(layout.faces.first { $0.name == "B" }?.at)
        touches.began([touch(1, a.x, a.y)])
        touches.moved([touch(1, b.x, b.y)])
        #expect(touches.state.buttons == .b)
        touches.moved([touch(1, 400, 200)])
        #expect(touches.state.buttons.isEmpty)
    }

    @Test("tapping a stick twice clicks it while the thumb stays")
    func stickClick() {
        var touches = PadTouches(layout)
        touches.began([touch(1, 100, 200, at: 0)])
        touches.ended([touch(1, 100, 200, at: 0.1)])
        touches.began([touch(1, 105, 200, at: 0.2)])
        #expect(touches.state.buttons == .leftThumb)
        touches.ended([touch(1, 105, 200, at: 0.3)])
        touches.began([touch(1, 105, 200, at: 1)])
        #expect(touches.state.buttons.isEmpty)
    }

    @Test("the controls don't lie on each other, on small and large iPhones", arguments: [
        CGSize(width: 667, height: 330), CGSize(width: 734, height: 372), CGSize(width: 836, height: 419),
    ])
    func layout(size: CGSize) {
        let layout = PadLayout(size)
        let shoulders = Array(layout.shoulders.values)
        for (index, one) in shoulders.enumerated() {
            #expect(CGRect(origin: .zero, size: size).contains(one))
            for other in shoulders.dropFirst(index + 1) { #expect(!one.intersects(other)) }
        }
        let bottom = layout.cross.y + layout.crossRadius
        #expect(bottom <= size.height)
        for face in layout.faces { #expect(!shoulders.contains { $0.contains(face.at) }) }
        #expect(hypot(layout.cross.x - layout.rightStick.x, 0) > layout.crossRadius + layout.stickRadius)
    }

    @Test("an attached controller's sticks win, its buttons come on top")
    func merged() {
        let glass = PadState(buttons: .a, leftTrigger: 10, left: .init(x: 5, y: 5))
        let real = PadState(buttons: .b, leftTrigger: 200, right: .init(x: 1, y: 0))
        let both = glass.merged(with: real)
        #expect(both.buttons == [.a, .b] && both.leftTrigger == 200)
        #expect(both.left == .init(x: 5, y: 5) && both.right == .init(x: 1, y: 0))
        #expect(both.differsInButtons(from: glass) && both.presses(after: glass))
        #expect(!glass.presses(after: both))
    }

    @Test("a moved stick gives way to a newer one, a button's press and release both go")
    func updates() {
        let still = RemoteInput.pad(PadState(), isUpdate: true)
        let moved = RemoteInput.pad(PadState(left: .init(x: 9, y: 0)), isUpdate: true)
        let press = RemoteInput.pad(PadState(buttons: .a), isUpdate: false)
        #expect(still.merged(with: moved) == moved)
        #expect(press.merged(with: moved) == nil && moved.merged(with: press) == nil)
        #expect(still.isUpdate && !press.isUpdate && RemoteInput.padOff.goesLate)
    }
}

@Suite("Air mouse and dictation")
struct AirMouseTests {
    @Test("a trembling hand moves nothing, a turn to the right moves right")
    func filter() {
        var filter = AirMouseFilter()
        var travel = (x: 0.0, y: 0.0)
        for index in 0..<50 {
            let step = filter.step(x: 0.02, y: 0.01, z: -0.01, at: Double(index) / 100, sensitivity: 1)
            travel.x += abs(step.dx)
            travel.y += abs(step.dy)
        }
        #expect(travel == (0, 0))
        for index in 50..<100 {
            let step = filter.step(x: -0.5, y: 0, z: -1, at: Double(index) / 100, sensitivity: 1)
            travel.x += step.dx
            travel.y += step.dy
        }
        #expect(travel.x > 500 && travel.y > 200)
        let bad = filter.step(x: .nan, y: 0, z: 0, at: 2, sensitivity: 1)
        #expect(bad == (0, 0))
    }

    @Test("the same turn is the same way at any sensor speed")
    func rate() {
        func travel(_ hertz: Double) -> Double {
            var filter = AirMouseFilter()
            return (0..<Int(hertz * 2)).reduce(0) { sum, index in
                sum + filter.step(x: 0, y: 0, z: -1, at: Double(index) / hertz, sensitivity: 1).dx
            }
        }
        #expect(abs(travel(50) / travel(100) - 1) < 0.05)
    }

    @Test("one finger aims and taps, two hold the pointer still, scroll and right-click")
    func pad() {
        var pad = AirPadTracker()
        pad.began([TouchSample(id: 1, position: .zero, time: 0)])
        #expect(pad.isHeld && !pad.isPaused)
        let click = pad.ended([1], at: 0.1)
        #expect(click == [.click(.left)])
        pad.began([TouchSample(id: 1, position: .zero, time: 1), TouchSample(id: 2, position: CGPoint(x: 40, y: 0), time: 1)])
        #expect(!pad.isHeld && pad.isPaused)
        var scrolled = 0.0
        for step in 1...10 {
            for case let .scroll(_, dy) in pad.moved([
                TouchSample(id: 1, position: CGPoint(x: 0, y: -Double(step) * 5), time: 1),
                TouchSample(id: 2, position: CGPoint(x: 40, y: -Double(step) * 5), time: 1),
            ]) { scrolled += dy }
        }
        #expect(scrolled > 2)
        _ = pad.ended([2], at: 1.1)
        #expect(!pad.isHeld, "the finger left over from scrolling doesn't aim")
        let after = pad.ended([1], at: 1.2)
        #expect(after.isEmpty)
        pad.began([TouchSample(id: 1, position: .zero, time: 2), TouchSample(id: 2, position: CGPoint(x: 40, y: 0), time: 2)])
        let right = pad.ended([1, 2], at: 2.1)
        #expect(right == [.click(.right)])
    }

    @Test("sentences are joined with one space and carry no line breaks")
    func sentences() {
        var joiner = UtteranceJoiner()
        let said = ["Hello\nthere ", "  ", "how\tare you"].map { joiner.next($0) }
        #expect(said == ["Hello there", "", " how are you"])
        joiner.reset()
        let new = joiner.next("New line")
        #expect(new == "New line")
    }
}
