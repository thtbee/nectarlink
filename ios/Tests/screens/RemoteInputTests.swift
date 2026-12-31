// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import Synchronization
import Testing

@testable import NectarLink

@Suite("Remote input")
struct RemoteInputTests {
    /// A PC that answers when it's told to.
    private final class SlowPC: Sendable {
        struct State {
            var got: [RemoteInput] = []
            var time: TimeInterval = 10
            var outcomes: [RemoteQueue.Outcome] = []
            var holding: CheckedContinuation<Void, Never>?
            var holds = true
        }

        struct Refused: Error {}

        let state = Mutex(State())

        func queue(refuses: Bool = false) -> RemoteQueue {
            RemoteQueue(
                now: { self.state.withLock { $0.time } },
                reason: { _ in "denied" },
                report: { outcome in self.state.withLock { $0.outcomes.append(outcome) } },
                send: { input in
                    await withCheckedContinuation { (answer: CheckedContinuation<Void, Never>) in
                        let now = self.state.withLock { state in
                            state.got.append(input)
                            if state.holds { state.holding = answer }
                            return !state.holds
                        }
                        if now { answer.resume() }
                    }
                    if refuses { throw Refused() }
                }
            )
        }

        func waitUntil(_ done: @Sendable (borrowing State) -> Bool) async throws {
            for _ in 0..<500 {
                if state.withLock({ done($0) }) { return }
                try await Task.sleep(for: .milliseconds(10))
            }
            Issue.record("the queue never got there")
        }

        /// Answers what's held after `wait` seconds, and everything after it at once.
        func answer(after wait: TimeInterval = 0) {
            let held = state.withLock { state in
                state.time += wait
                state.holds = false
                defer { state.holding = nil }
                return state.holding
            }
            held?.resume()
        }
    }

    @Test("movement adds up while the PC is busy, and clicks keep their place")
    func coalesces() async throws {
        let pc = SlowPC()
        let queue = pc.queue()
        queue.add(.move(dx: 1, dy: 1))
        try await pc.waitUntil { $0.got.count == 1 }
        queue.add(.move(dx: 2, dy: 0))
        queue.add(.scroll(dx: 0, dy: 1))
        queue.add(.move(dx: 3, dy: 4))
        queue.add(.button(.left, .click))
        queue.add(.move(dx: 5, dy: 0))
        queue.add(.move(dx: 6, dy: 0))
        #expect(queue.count == 4)
        pc.answer()
        try await pc.waitUntil { $0.outcomes.count == 5 }
        #expect(pc.state.withLock { $0.got } == [
            .move(dx: 1, dy: 1), .move(dx: 5, dy: 4), .scroll(dx: 0, dy: 1),
            .button(.left, .click), .move(dx: 11, dy: 0),
        ])
    }

    @Test("of the laser's places only the last goes, and it goes out after them")
    func laser() async throws {
        let pc = SlowPC()
        let queue = pc.queue()
        queue.add(.laser(x: 0.1, y: 0.1))
        try await pc.waitUntil { $0.got.count == 1 }
        queue.add(.laser(x: 0.2, y: 0.2))
        queue.add(.laser(x: 0.3, y: 0.3))
        queue.add(.laserOff)
        pc.answer()
        try await pc.waitUntil { $0.outcomes.count == 3 }
        #expect(pc.state.withLock { $0.got } == [.laser(x: 0.1, y: 0.1), .laser(x: 0.3, y: 0.3), .laserOff])
    }

    @Test("keys that waited behind a stuck PC aren't sent, but a held button is let go")
    func late() async throws {
        let pc = SlowPC()
        let queue = pc.queue()
        queue.add(.button(.left, .down))
        try await pc.waitUntil { $0.got.count == 1 }
        queue.add(.key("delete", []))
        queue.add(.button(.left, .up))
        queue.add(.said("still wanted"))
        pc.answer(after: 2)
        try await pc.waitUntil { $0.outcomes.count == 4 }
        #expect(pc.state.withLock { $0.got } == [.button(.left, .down), .button(.left, .up), .said("still wanted")])
        #expect(pc.state.withLock { $0.outcomes[1] } == .late(.key("delete", [])))
        // What's pressed after that is on time again.
        queue.add(.key("delete", []))
        try await pc.waitUntil { $0.got.count == 4 }
    }

    @Test("a refusal is told, and the next input still goes")
    func refused() async throws {
        let pc = SlowPC()
        pc.state.withLock { $0.holds = false }
        let queue = pc.queue(refuses: true)
        queue.add([.text("a"), .text("b")])
        try await pc.waitUntil { $0.outcomes.count == 2 }
        #expect(pc.state.withLock { $0.outcomes } == [
            .failed(.text("a"), reason: "denied"), .failed(.text("b"), reason: "denied"),
        ])
    }

    /// How long the queue itself holds a movement: a second of a finger on a 120 Hz screen.
    @Test("a movement goes out within the frame it was made in")
    func pace() async throws {
        struct Sent {
            var waits: [TimeInterval] = []
            var travel = 0.0
        }
        let sent = Mutex(Sent()), added = Mutex(TimeInterval(0))
        let clock: @Sendable () -> TimeInterval = { ProcessInfo.processInfo.systemUptime }
        let queue = RemoteQueue(reason: { _ in "" }, report: { _ in }, send: { input in
            let wait = clock() - added.withLock { $0 }
            guard case let .move(dx, _) = input else { return }
            sent.withLock {
                $0.waits.append(wait)
                $0.travel += dx
            }
        })
        for _ in 0..<120 {
            added.withLock { $0 = clock() }
            queue.add(.move(dx: 1, dy: 0))
            try await Task.sleep(for: .microseconds(8_333))
        }
        for _ in 0..<100 where sent.withLock({ $0.travel }) < 120 { try await Task.sleep(for: .milliseconds(10)) }
        let (waits, travel) = sent.withLock { ($0.waits.sorted(), $0.travel) }
        #expect(travel == 120, "no step is lost")
        let median = waits[waits.count / 2]
        print("NL-MEASURED touchpad_queue_ms \((median * 1000).formatted(.number.precision(.fractionLength(3))))")
        #expect(median < 0.008)
    }

    @Test("a long queue the PC answers steadily is never late")
    func steady() {
        var backlog = InputBacklog()
        for second in 0..<20 {
            backlog.sending(at: Double(second))
            backlog.answered(at: Double(second) + 1)
        }
        #expect(!backlog.isLate(0))
        backlog.sending(at: 20)
        backlog.answered(at: 21.5)
        #expect(backlog.isLate(21))
        #expect(!backlog.isLate(21.5))
    }

    @Test("the log gets one line at once, then the count every ten seconds")
    func dropLines() {
        var limiter = InputDropLimiter()
        let lines = [0, 1, 9, 10, 11].map { limiter.note("late", at: $0) }
        #expect(lines == [1, nil, nil, 3, nil])
        let other = limiter.note("denied", at: 1)
        #expect(other == 1)
    }
}

@Suite("Typing")
struct TypingTests {
    @Test("a corrected word comes out as backspaces and the new word", arguments: [
        ("", "a", 0, "a"),
        ("teh", "the ", 2, "he "),
        ("abc", "ab", 1, ""),
        ("abc", "abc", 0, ""),
        ("hey \u{1F600}", "hey \u{1F602}", 1, "\u{1F602}"),
        ("hey \u{1F600}", "hey ", 1, ""),
        ("abc", "axc", 2, "xc"),
    ])
    func diff(old: String, new: String, backspaces: Int, added: String) {
        #expect(TypingDiff(from: old, to: new) == TypingDiff(backspaces: backspaces, added: added))
    }

    @Test("long text is cut between characters into pieces the PC takes")
    func pieces() {
        let text = String(repeating: "é\u{1F600}x", count: 100)
        let pieces = RemoteText.inputs(for: text).map { input in
            if case let .text(piece) = input { piece } else { "" }
        }
        #expect(pieces.count == 3)
        #expect(pieces.allSatisfy { $0.utf8.count <= RemoteText.maxBytes && !$0.isEmpty })
        #expect(pieces.joined() == text)
    }

    @Test("line breaks and tabs are keys, other control characters go")
    func controls() {
        #expect(RemoteText.inputs(for: "a\nb\tc\u{7}") == [
            .text("a"), .key("enter", []), .text("b"), .key("tab", []), .text("c"),
        ])
        #expect(RemoteText.inputs(for: "\u{1}").isEmpty)
    }
}

@Suite("Slides")
struct SlidesTests {
    @Test("a still phone keeps the dot under the finger")
    func still() {
        var aim = LaserAim()
        aim.press(x: 0.2, y: 0.8)
        let moved = [aim.tilt(yaw: 1, pitch: 0.4), aim.tilt(yaw: 1, pitch: 0.4)]
        #expect(moved == [false, false])
        #expect(aim.x == 0.2 && aim.y == 0.8)
    }

    @Test("tilting moves it from there, also across the angle where the sensor starts over")
    func tilt() {
        var aim = LaserAim()
        aim.press(x: 0.5, y: 0.5)
        _ = aim.tilt(yaw: .pi - 0.05, pitch: 0)
        let moved = aim.tilt(yaw: -.pi + 0.05, pitch: 0.1)
        #expect(moved)
        #expect(abs(aim.x - (0.5 + 0.1 / 0.65)) < 0.0001)
        #expect(abs(aim.y - 0.7) < 0.0001)
        _ = aim.tilt(yaw: 0, pitch: 9)
        #expect(aim.y == 1)
    }

    @Test("a finger that drags it leads until it lifts")
    func drag() {
        var aim = LaserAim()
        aim.press(x: 0.5, y: 0.5)
        _ = aim.tilt(yaw: 0, pitch: 0)
        aim.drag(x: 0.9, y: 1.4)
        #expect(aim.x == 0.9 && aim.y == 1)
        let tiltedWhileDragging = aim.tilt(yaw: 0.3, pitch: 0.3)
        #expect(!tiltedWhileDragging)
        aim.press(x: 0.1, y: 0.1)
        _ = aim.tilt(yaw: 0, pitch: 0)
        let follows = aim.tilt(yaw: 0.1, pitch: 0)
        #expect(follows)
    }

    @Test("the timer counts over pauses and starts over")
    func timer() {
        let start = Date(timeIntervalSince1970: 1_000)
        var timer = SlideTimer()
        #expect(!timer.isUsed)
        timer.start(at: start)
        timer.pause(at: start.addingTimeInterval(60))
        #expect(timer.elapsed(at: start.addingTimeInterval(500)) == 60)
        timer.start(at: start.addingTimeInterval(500))
        #expect(timer.elapsed(at: start.addingTimeInterval(530)) == 90)
        #expect(SlideTimer.text(247).hasSuffix("4:07"))
        #expect(SlideTimer.text(3729).hasSuffix("1:02:09"))
        timer.reset()
        #expect(timer.elapsed(at: start) == 0 && !timer.isUsed)
    }
}
