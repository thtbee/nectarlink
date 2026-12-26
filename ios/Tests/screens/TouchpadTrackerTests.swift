// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation
import Testing

@testable import NectarLink

@Suite("Touchpad")
struct TouchpadTrackerTests {
    /// Fingers on a pad, moved in steps of a 120 Hz screen.
    private struct Hand {
        var pad: TouchpadTracker
        var time = 100.0
        var points: [CGPoint] = []
        var out: [TouchpadTracker.Output] = []

        init(gestures: Bool = true, sensitivity: Double = 1) {
            pad = TouchpadTracker(sensitivity: sensitivity, gestures: gestures)
        }

        private func samples() -> [TouchSample] {
            points.enumerated().map { TouchSample(id: $0.offset, position: $0.element, time: time) }
        }

        mutating func down(_ fingers: Int, spread: Double = 40) {
            points = (0..<fingers).map { CGPoint(x: 100 + Double($0) * spread, y: 200) }
            out += pad.began(samples())
        }

        mutating func add() {
            points.append(CGPoint(x: 160, y: 200))
            out += pad.began([TouchSample(id: points.count - 1, position: points[points.count - 1], time: time)])
        }

        mutating func move(x: Double, y: Double, steps: Int = 20, each: TimeInterval = 1.0 / 120) {
            for _ in 0..<steps {
                time += each
                points = points.map { CGPoint(x: $0.x + x / Double(steps), y: $0.y + y / Double(steps)) }
                out += pad.moved(samples())
            }
        }

        mutating func pinch(by distance: Double, steps: Int = 30) {
            for _ in 0..<steps {
                time += 1.0 / 120
                points[0].x -= distance / Double(steps)
                points[1].x += distance / Double(steps)
                out += pad.moved(samples())
            }
        }

        mutating func up(after wait: TimeInterval = 0.05) {
            time += wait
            out += pad.ended(Array(points.indices), at: time)
            points = []
        }

        mutating func tap(_ fingers: Int = 1) {
            down(fingers)
            up()
        }

        var gestures: [PCGesture] {
            out.compactMap { if case let .gesture(gesture) = $0 { gesture } else { nil } }
        }

        var travel: (x: Double, y: Double) {
            out.reduce((0, 0)) { sum, next in
                if case let .move(dx, dy) = next { (sum.0 + dx, sum.1 + dy) } else { sum }
            }
        }

        var scrolled: (x: Double, y: Double) {
            out.reduce((0, 0)) { sum, next in
                if case let .scroll(dx, dy) = next { (sum.0 + dx, sum.1 + dy) } else { sum }
            }
        }
    }

    @Test("one, two, three and four fingers tap")
    func taps() {
        var hand = Hand()
        hand.tap(1)
        hand.time += 1
        hand.tap(2)
        hand.time += 1
        hand.tap(3)
        hand.time += 1
        hand.tap(4)
        #expect(hand.out == [
            .button(.left, .click), .button(.right, .click), .gesture(.search), .gesture(.notifications),
        ])
    }

    @Test("a PC without gestures gets clicks and scrolling only")
    func withoutGestures() {
        var hand = Hand(gestures: false)
        hand.tap(3)
        hand.down(3)
        hand.move(x: 0, y: -80)
        hand.up()
        #expect(hand.gestures.isEmpty)
        #expect(hand.scrolled.y > 0)
    }

    @Test("a finger that stays or wanders isn't a tap")
    func notATap() {
        var long = Hand()
        long.down(1)
        long.up(after: 0.4)
        #expect(long.out.isEmpty)

        var wandered = Hand()
        wandered.down(1)
        wandered.move(x: 20, y: 0, steps: 5)
        wandered.up()
        #expect(!wandered.out.contains(.button(.left, .click)))
    }

    @Test("two quick taps are two clicks, so the PC sees a double click")
    func doubleTap() {
        var hand = Hand()
        hand.tap()
        hand.time += 0.1
        hand.tap()
        #expect(hand.out == [.button(.left, .click), .button(.left, .click)])
    }

    @Test("tap, then drag holds the button until the finger lifts")
    func tapAndDrag() {
        var hand = Hand()
        hand.tap()
        hand.time += 0.1
        hand.out = []
        hand.down(1)
        hand.move(x: 60, y: 0)
        #expect(hand.pad.isDragging)
        hand.up()
        #expect(!hand.pad.isDragging)
        let buttons = hand.out.filter { if case .button = $0 { true } else { false } }
        #expect(buttons == [.button(.left, .down), .button(.left, .up)])
        // The press comes before the first step that goes further than a tap would.
        #expect(hand.travel.x > 0)
    }

    @Test("a tap long ago doesn't turn a move into a drag")
    func lateMove() {
        var hand = Hand()
        hand.tap()
        hand.time += 0.5
        hand.down(1)
        hand.move(x: 60, y: 0)
        #expect(!hand.pad.isDragging)
    }

    @Test("whatever is held on the PC is let go when iOS takes the touches")
    func cancelled() {
        var hand = Hand()
        hand.tap()
        hand.time += 0.1
        hand.down(1)
        hand.move(x: 60, y: 0)
        let letGo = hand.pad.cancelled()
        #expect(letGo == [.button(.left, .up)])
        #expect(hand.pad.fingerCount == 0)
        let again = hand.pad.cancelled()
        #expect(again.isEmpty)

        var switching = Hand()
        switching.down(3)
        switching.move(x: 40, y: 0)
        let done = switching.pad.cancelled()
        #expect(done == [.gesture(.switcherDone)])
    }

    @Test("a second finger ends a drag")
    func secondFingerEndsDrag() {
        var hand = Hand()
        hand.tap()
        hand.time += 0.1
        hand.down(1)
        hand.move(x: 60, y: 0)
        hand.out = []
        hand.add()
        #expect(hand.out == [.button(.left, .up)])
    }

    @Test("quick moves go further than slow ones over the same way")
    func ballistics() {
        var slow = Hand()
        slow.down(1)
        slow.move(x: 60, y: 0, steps: 240)
        var quick = Hand()
        quick.down(1)
        quick.move(x: 60, y: 0, steps: 6)
        #expect(slow.travel.x > 100)
        #expect(quick.travel.x > slow.travel.x * 1.8)
        #expect(abs(quick.travel.y) < 0.001)
    }

    @Test("the pointer speed setting multiplies the way")
    func sensitivity() {
        var usual = Hand()
        usual.down(1)
        usual.move(x: 30, y: 12)
        var double = Hand(sensitivity: 2)
        double.down(1)
        double.move(x: 30, y: 12)
        #expect(abs(double.travel.x - 2 * usual.travel.x) < 0.001)
        #expect(abs(double.travel.y - 2 * usual.travel.y) < 0.001)
    }

    @Test("two fingers scroll the page with them, and the finger left over moves nothing")
    func scroll() {
        var hand = Hand()
        hand.down(2)
        hand.move(x: 0, y: -100)
        #expect(hand.scrolled.y > 5)
        #expect(hand.gestures.isEmpty)
        hand.out = []
        hand.out += hand.pad.ended([1], at: hand.time)
        hand.points.removeLast()
        hand.move(x: 50, y: 50)
        #expect(hand.out.isEmpty)
        hand.up()
        #expect(hand.out.isEmpty)
    }

    @Test("two fingers spread zoom in, and close zoom out")
    func pinch() {
        var hand = Hand()
        hand.down(2)
        hand.pinch(by: 60)
        #expect(!hand.gestures.isEmpty)
        #expect(hand.gestures.allSatisfy { $0 == .zoomIn })
        #expect(hand.scrolled.y == 0)
        let steps = hand.gestures.count
        hand.out = []
        hand.pinch(by: -60)
        #expect(hand.gestures.allSatisfy { $0 == .zoomOut })
        #expect(abs(hand.gestures.count - steps) <= 1)
    }

    @Test("a finger put down again beside the other isn't a pinch")
    func fingerAgain() {
        var hand = Hand()
        hand.down(2, spread: 40)
        hand.out += hand.pad.ended([1], at: hand.time)
        hand.out += hand.pad.began([TouchSample(id: 7, position: CGPoint(x: 300, y: 200), time: hand.time)])
        hand.out += hand.pad.moved([TouchSample(id: 7, position: CGPoint(x: 301, y: 200), time: hand.time + 0.01)])
        #expect(hand.gestures.isEmpty)
    }

    @Test("three and four fingers up and down, once each", arguments: [3, 4])
    func swipes(fingers: Int) {
        var up = Hand()
        up.down(fingers)
        up.move(x: 0, y: -120)
        up.up()
        #expect(up.gestures == [.taskView])

        var down = Hand()
        down.down(fingers)
        down.move(x: 0, y: 120)
        down.up()
        #expect(down.gestures == [.showDesktop])
        #expect(down.scrolled.y == 0)
    }

    @Test("three fingers sideways walk the app switcher and pick on lifting")
    func switcher() {
        var hand = Hand()
        hand.down(3)
        hand.move(x: 100, y: 0, steps: 50)
        hand.move(x: -80, y: 0, steps: 50)
        hand.up()
        #expect(hand.gestures.first == .switcherNext)
        #expect(hand.gestures.contains(.switcherPrevious))
        #expect(hand.gestures.last == .switcherDone)
        #expect(hand.gestures.filter { $0 == .switcherDone }.count == 1)
    }

    @Test("four fingers sideways switch desktops, once")
    func desktops() {
        var hand = Hand()
        hand.down(4)
        hand.move(x: -200, y: 0)
        hand.up()
        #expect(hand.gestures == [.desktopNext])
    }

    @Test("the strip scrolls a notch at a time, against the finger")
    func strip() {
        var strip = ScrollStrip()
        let steps = [10, 10, -1].map { strip.drag(points: $0) }
        #expect(steps[0] == nil && steps[2] == nil)
        #expect((steps[1] ?? 0) < -1)
    }
}
