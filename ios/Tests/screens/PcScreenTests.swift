// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import CoreGraphics
import Foundation
import Testing
@testable import NectarLink

@Suite("The PC's picture")
struct PictureMathTests {
    /// Upright: 400 wide, the picture 225 tall in the middle.
    private let upright = PictureMath(view: CGSize(width: 400, height: 625), aspect: 16.0 / 9)

    @Test("the picture is fitted, with bars on the sides it doesn't fill")
    func fits() {
        #expect(upright.frame == CGRect(x: 0, y: 200, width: 400, height: 225))
        let sideways = PictureMath(view: CGSize(width: 800, height: 360), aspect: 16.0 / 9)
        #expect(sideways.frame == CGRect(x: 80, y: 0, width: 640, height: 360))
        #expect(PictureMath(view: .zero, aspect: .nan).frame.width > 0)
    }

    @Test("a finger finds the PC's point under it, also zoomed in")
    func points() {
        #expect(upright.point(under: CGPoint(x: 100, y: 312.5), PictureZoom()) == ScreenPoint(x: 0.25, y: 0.5))
        // Beside the picture it's the nearest edge.
        #expect(upright.point(under: CGPoint(x: 200, y: 0), PictureZoom()) == ScreenPoint(x: 0.5, y: 0))
        let zoom = upright.pinched(PictureZoom(), focus: CGPoint(x: 100, y: 312.5), factor: 2, pan: .zero)
        let still = upright.point(under: CGPoint(x: 100, y: 312.5), zoom)
        #expect(abs(still.x - 0.25) < 0.001 && abs(still.y - 0.5) < 0.001, "what's under the fingers stays there")
        let place = upright.place(of: ScreenPoint(x: 0.25, y: 0.5), zoom)
        #expect(abs(place.x - 100) < 0.01 && abs(place.y - 312.5) < 0.01)
    }

    @Test("a zoomed picture covers the view and never leaves it")
    func staysInside() {
        let zoom = upright.pinched(PictureZoom(), focus: CGPoint(x: 0, y: 312), factor: 4, pan: CGVector(dx: 500, dy: -900))
        let rect = upright.rect(zoom)
        #expect(rect.minX <= 0.001 && rect.maxX >= 399.999)
        #expect(rect.minY <= 0.001 && rect.maxY >= 624.999)
        #expect(upright.pinched(zoom, focus: .zero, factor: 100, pan: .zero).scale == PictureMath.most)
        #expect(upright.pinched(zoom, focus: .zero, factor: 0.01, pan: .zero) == PictureZoom(), "nearly whole is whole")
    }

    @Test("the pointer moves as far as the finger, and the zoomed picture follows it")
    func pointer() {
        let moved = upright.moved(.middle, by: CGVector(dx: 40, dy: 0), PictureZoom(), speed: 1)
        #expect(abs(moved.x - 0.6) < 0.0001 && moved.y == 0.5)
        #expect(upright.moved(.middle, by: CGVector(dx: 9000, dy: -9000), PictureZoom(), speed: 1) == ScreenPoint(x: 1, y: 0))
        let zoom = upright.pinched(PictureZoom(), focus: CGPoint(x: 0, y: 312.5), factor: 4, pan: .zero)
        let far = ScreenPoint(x: 0.9, y: 0.5)
        let followed = upright.following(far, zoom)
        let place = upright.place(of: far, followed)
        #expect(place.x <= 360.001 && place.x >= 39.999)
        let seen = upright.visible(far, zoom)
        #expect(seen.x < 0.3, "brought into the corner that shows")
    }
}

@Suite("Fingers on the PC's picture")
struct ScreenTrackerTests {
    private func tracker(_ mode: ScreenTracker.Mode = .touch, canSwipe: Bool = false) -> ScreenTracker {
        var tracker = ScreenTracker()
        tracker.setPicture(PictureMath(view: CGSize(width: 400, height: 225), aspect: 16.0 / 9))
        _ = tracker.setLive(true)
        _ = tracker.setMode(mode)
        tracker.canSwipe = canSwipe
        return tracker
    }

    private func finger(_ id: Int, _ x: Double, _ y: Double, _ time: Double) -> TouchSample {
        TouchSample(id: id, position: CGPoint(x: x, y: y), time: time)
    }

    private func touch(_ step: TouchStep, _ x: Double, _ y: Double) -> ScreenTracker.Output { .input(.touch(step, ScreenPoint(x: x, y: y))) }

    @Test("a tap touches the PC where it lands")
    func tap() {
        var t = tracker()
        #expect(t.began([finger(1, 100, 112.5, 0)]).isEmpty, "nothing yet: a second finger may come")
        #expect(t.ended([1], at: 0.05) == [touch(.down, 0.25, 0.5), touch(.up, 0.25, 0.5)])
    }

    @Test("a still finger presses after a moment, and holds until it lifts")
    func press() {
        var t = tracker()
        _ = t.began([finger(1, 200, 112.5, 0)])
        #expect(t.deadline == ScreenTracker.pressDelay)
        #expect(t.passed(0.05).isEmpty)
        #expect(t.passed(0.09) == [touch(.down, 0.5, 0.5)])
        #expect(t.deadline == nil)
        #expect(t.ended([1], at: 2) == [touch(.up, 0.5, 0.5)])
    }

    @Test("a drag starts where the finger went down")
    func drag() {
        var t = tracker()
        _ = t.began([finger(1, 100, 112.5, 0)])
        #expect(t.moved([finger(1, 105, 112.5, 0.01)]).isEmpty)
        #expect(t.moved([finger(1, 200, 112.5, 0.02)]) == [touch(.down, 0.25, 0.5), touch(.move, 0.5, 0.5)])
        #expect(t.ended([1], at: 0.03) == [touch(.up, 0.5, 0.5)])
    }

    @Test("beside the picture, and while the PC takes nothing, no finger reaches it")
    func elsewhere() {
        var t = tracker()
        t.setPicture(PictureMath(view: CGSize(width: 400, height: 625), aspect: 16.0 / 9))
        _ = t.began([finger(1, 200, 20, 0)])
        #expect(t.ended([1], at: 0.05).isEmpty)
        _ = t.setLive(false)
        _ = t.began([finger(1, 200, 312, 1)])
        #expect(t.ended([1], at: 1.05).isEmpty)
        #expect(t.click(.left).isEmpty)
    }

    @Test("a press the PC holds lets go when its screen is covered, and the touch is over")
    func cut() {
        var t = tracker()
        _ = t.began([finger(1, 200, 112.5, 0)])
        _ = t.passed(0.1)
        #expect(t.setLive(false) == [touch(.up, 0.5, 0.5)])
        _ = t.setLive(true)
        #expect(t.moved([finger(1, 300, 112.5, 1)]).isEmpty)
        #expect(t.ended([1], at: 1.1).isEmpty)
    }

    @Test("two fingers scroll the PC, or right-click with a quick tap, and never click first")
    func twoFingers() {
        var t = tracker()
        _ = t.began([finger(1, 180, 100, 0)])
        #expect(t.began([finger(2, 220, 100, 0.03)]).isEmpty)
        #expect(t.moved([finger(1, 180, 84, 0.05), finger(2, 220, 84, 0.05)]) == [.input(.scrollAt(ScreenPoint(x: 0.45, y: 100.0 / 225), dx: 0, dy: 1))])
        #expect(t.ended([1, 2], at: 0.1).isEmpty)

        _ = t.began([finger(1, 200, 112.5, 1)])
        _ = t.began([finger(2, 240, 112.5, 1.02)])
        #expect(t.ended([1], at: 1.1).isEmpty)
        #expect(t.ended([2], at: 1.12) == [touch(.move, 0.5, 0.5), .input(.button(.right, .click))])
    }

    @Test("two fingers apart zoom the picture and send the PC nothing")
    func pinch() {
        var t = tracker()
        _ = t.began([finger(1, 180, 112.5, 0), finger(2, 220, 112.5, 0)])
        #expect(t.moved([finger(1, 140, 112.5, 0.05), finger(2, 260, 112.5, 0.05)]).isEmpty)
        #expect(abs(t.zoom.scale - 3) < 0.001)
        #expect(t.ended([1, 2], at: 0.1).isEmpty)
        #expect(t.startOver().isEmpty)
        #expect(!t.zoom.isZoomed)
    }

    @Test("three fingers sideways go to the next screen; the PC gets nothing")
    func threeFingers() {
        var t = tracker(canSwipe: true)
        _ = t.began([finger(1, 200, 100, 0), finger(2, 240, 100, 0.01), finger(3, 280, 100, 0.02)])
        let out = t.moved([finger(1, 170, 100, 0.05), finger(2, 210, 100, 0.05), finger(3, 250, 100, 0.05)])
        #expect(out == [.swipe(.moved(-30))])
        guard case let .swipe(.ended(way, velocity))? = t.ended([1, 2, 3], at: 0.06).first else {
            Issue.record("the swipe didn't end")
            return
        }
        #expect(way == -30 && velocity < 0)

        var other = tracker(canSwipe: false)
        _ = other.began([finger(1, 200, 100, 0), finger(2, 240, 100, 0.01), finger(3, 280, 100, 0.02)])
        #expect(other.moved([finger(1, 100, 100, 0.05), finger(2, 140, 100, 0.05), finger(3, 180, 100, 0.05)]).isEmpty)
        #expect(other.ended([1, 2, 3], at: 0.06).isEmpty)
    }

    @Test("as a pointer a finger moves it from where it is, taps click there, holding drags")
    func pointerMode() {
        var t = tracker(.pointer)
        _ = t.began([finger(1, 20, 20, 0)])
        #expect(t.moved([finger(1, 60, 20, 0.01)]) == [touch(.move, 0.6, 0.5)])
        #expect(t.ended([1], at: 0.02).isEmpty)

        _ = t.began([finger(1, 300, 200, 1)])
        #expect(t.ended([1], at: 1.05) == [touch(.down, 0.6, 0.5), touch(.up, 0.6, 0.5)])

        _ = t.began([finger(1, 100, 100, 2)])
        #expect(t.passed(2.4) == [touch(.down, 0.6, 0.5), .held])
        #expect(t.isHolding)
        #expect(t.moved([finger(1, 140, 100, 2.5)]) == [touch(.move, 0.7, 0.5)])
        #expect(t.ended([1], at: 2.6) == [touch(.up, 0.7, 0.5)])
        #expect(!t.isHolding)
        #expect(t.click(.right) == [touch(.move, 0.7, 0.5), .input(.button(.right, .click))])
    }

    @Test("which swipes switch, and how the last screen gives")
    func swipes() {
        #expect(ScreenSwipe.decided(-120, velocity: 0, width: 400, from: 0, of: 2) == 1)
        #expect(ScreenSwipe.decided(-60, velocity: 0, width: 400, from: 0, of: 2) == nil)
        #expect(ScreenSwipe.decided(-60, velocity: -900, width: 400, from: 0, of: 2) == 1)
        #expect(ScreenSwipe.decided(-120, velocity: 900, width: 400, from: 0, of: 2) == nil, "flicked back")
        #expect(ScreenSwipe.decided(120, velocity: 900, width: 400, from: 0, of: 2) == nil, "nothing before the first")
        #expect(ScreenSwipe.offset(-100, width: 400, from: 0, of: 2) == -100)
        #expect((0..<61).contains(ScreenSwipe.offset(4000, width: 400, from: 0, of: 2)))
    }

    @Test("moves and wheel turns that wait become one; a finger's lift always goes")
    func queued() {
        let (a, b) = (ScreenPoint(x: 0.1, y: 0.1), ScreenPoint(x: 0.2, y: 0.2))
        #expect(RemoteInput.touch(.move, a).merged(with: .touch(.move, b)) == .touch(.move, b))
        #expect(RemoteInput.touch(.down, a).merged(with: .touch(.move, b)) == nil)
        #expect(RemoteInput.scrollAt(a, dx: 1, dy: 2).merged(with: .scrollAt(b, dx: 1, dy: 1)) == .scrollAt(b, dx: 2, dy: 3))
        #expect(RemoteInput.touch(.up, a).goesLate && !RemoteInput.touch(.down, a).goesLate)
    }
}

@Suite("The PC's video")
struct VideoTests {
    private func units(_ bytes: [UInt8], _ codec: VideoCodec = .h264) -> (VideoUnits, [UInt8]) {
        bytes.withUnsafeBytes { raw in
            let units = VideoUnits(raw, codec: codec)
            var out = [UInt8](repeating: 0, count: units.length)
            out.withUnsafeMutableBytes { units.write(from: raw, into: $0) }
            return (units, out)
        }
    }

    @Test("a whole picture comes apart into parameters and units with their lengths")
    func whole() {
        let sps: [UInt8] = [0x67, 1, 2], pps: [UInt8] = [0x68, 3], idr: [UInt8] = [0x65, 9, 0, 0, 3, 1, 8]
        let (units, out) = units([0, 0, 0, 1, 0x09, 0x10, 0, 0, 0, 1] + sps + [0, 0, 1] + pps + [0, 0, 0, 1] + idr)
        #expect(units.parameters.count == 2)
        #expect(units.parameters.map(\.count) == [3, 2])
        #expect(out == [0, 0, 0, 7] + idr)
    }

    @Test("several slices are kept in order, and H.265 has three parameter sets")
    func slices() {
        let (_, out) = units([0, 0, 1, 0x41, 5, 0, 0, 1, 0x41, 6, 7])
        #expect(out == [0, 0, 0, 2, 0x41, 5, 0, 0, 0, 3, 0x41, 6, 7])
        let (units, picture) = units([0, 0, 1, 0x40, 1, 0, 0, 1, 0x42, 1, 0, 0, 1, 0x44, 1, 0, 0, 1, 0x26, 1, 7], .h265)
        #expect(units.parameters.count == 3)
        #expect(picture == [0, 0, 0, 3, 0x26, 1, 7])
    }

    @Test("what isn't video makes nothing", arguments: [[], [1], [0, 0], [0, 0, 1], [0, 0, 0, 1, 0, 0, 0], [5, 6, 7, 8]] as [[UInt8]])
    func broken(bytes: [UInt8]) {
        #expect(units(bytes).0.length == 0)
    }

    @Test("after another screen was asked for, pictures of the old one don't show")
    func gate() {
        var gate = VideoGate()
        gate.begin(nil, at: 0)
        #expect(gate.admit(isWhole: true, at: 0.1) == .drop, "no format yet")
        gate.format(1)
        #expect(gate.admit(isWhole: false, at: 0.2) == .dropAndAsk)
        #expect(gate.admit(isWhole: false, at: 0.2) == .drop, "asked once")
        #expect(gate.admit(isWhole: true, at: 0.3) == .show)
        #expect(gate.admit(isWhole: false, at: 0.4) == .show)
        gate.begin(2, at: 1)
        #expect(gate.admit(isWhole: true, at: 1.1) == .drop)
        gate.format(1)
        #expect(gate.admit(isWhole: true, at: 1.2) == .drop, "a format of the old screen that came late")
        gate.format(2)
        #expect(gate.admit(isWhole: true, at: 1.3) == .show)
        gate.lost()
        #expect(gate.admit(isWhole: false, at: 1.4) == .drop)
        #expect(gate.admit(isWhole: true, at: 1.5) == .show)
    }

    @Test("a PC that doesn't say which screen it shows is believed after a while")
    func patience() {
        var gate = VideoGate()
        gate.begin(nil, at: 0)
        gate.format(nil)
        #expect(gate.admit(isWhole: true, at: 0.1) == .show)
        gate.begin(2, at: 1)
        #expect(gate.admit(isWhole: true, at: 2) == .drop)
        #expect(gate.admit(isWhole: true, at: 1 + VideoGate.patience) == .show)
    }

    @Test("sharper and smoother cost more; over the internet it's kept small")
    func quality() {
        #expect(ScreenQuality(height: 1080, rate: 60).bitrate == 12_000_000)
        #expect(ScreenQuality(height: 1440, rate: 90).bitrate == 20_000_000)
        #expect(ScreenQuality(height: 720, rate: 30).longSide == 1280)
        #expect(ScreenQuality.usual.through(internet: true) == ScreenQuality(height: 720, rate: 30))
        #expect(ScreenQuality.rates(display: 60) == [30, 60] && ScreenQuality.rates(display: 120) == [30, 60, 90])
    }
}

@Suite("The PC's sound")
struct SoundBufferTests {
    private func read(_ buffer: inout SoundBuffer, _ count: Int) -> [Float] {
        var out = [Float](repeating: 9, count: count)
        out.withUnsafeMutableBufferPointer { room in buffer.read(count, into: [room]) }
        return out
    }

    private func pcm(_ value: Int16, frames: Int) -> Data {
        Data([Int16](repeating: value.littleEndian, count: frames).flatMap { value in withUnsafeBytes(of: value) { Array($0) } })
    }

    @Test("it gathers a little first, then plays, and gathers again when it ran dry")
    func gathers() {
        var buffer = SoundBuffer(sampleRate: 1000, channels: 1)
        buffer.add(pcm(16384, frames: 40))
        #expect(read(&buffer, 10) == [Float](repeating: 0, count: 10))
        buffer.add(pcm(16384, frames: 10))
        #expect(read(&buffer, 30) == [Float](repeating: 0.5, count: 30))
        #expect(read(&buffer, 30) == [Float](repeating: 0.5, count: 20) + [Float](repeating: 0, count: 10))
        buffer.add(pcm(16384, frames: 40))
        #expect(read(&buffer, 1) == [0])
    }

    @Test("what piles up is dropped, the oldest first")
    func bounded() {
        var buffer = SoundBuffer(sampleRate: 1000, channels: 1)
        buffer.add(pcm(-16384, frames: 100))
        buffer.add(pcm(16384, frames: 150))
        #expect(buffer.frames == 150)
        #expect(read(&buffer, 1) == [0.5])
    }

    @Test("two channels stay apart, and half a frame is left out")
    func stereo() {
        var buffer = SoundBuffer(sampleRate: 100, channels: 2)
        var data = Data()
        for _ in 0..<5 { data += pcm(16384, frames: 1) + pcm(-16384, frames: 1) }
        buffer.add(data + Data([1, 2]))
        #expect(buffer.frames == 5)
        var left = [Float](repeating: 9, count: 5), right = left
        left.withUnsafeMutableBufferPointer { l in right.withUnsafeMutableBufferPointer { r in buffer.read(5, into: [l, r]) } }
        #expect(left == [Float](repeating: 0.5, count: 5) && right == [Float](repeating: -0.5, count: 5))
    }
}

@Suite("The viewer's buttons")
struct ScreenSetupTests {
    @Test("they're kept by name, and what this version doesn't know is left out")
    func kept() throws {
        let defaults = try #require(UserDefaults(suiteName: "screen.setup.test"))
        defaults.removePersistentDomain(forName: "screen.setup.test")
        #expect(ScreenSetup.load("pc", from: defaults).buttons == ScreenButton.ready)
        var setup = ScreenSetup()
        setup.buttons = [.undo, .deck("t1"), .mode]
        setup.hasTouchpad = false
        setup.save("pc", in: defaults)
        #expect(ScreenSetup.load("pc", from: defaults) == setup)
        #expect(ScreenSetup.load("other", from: defaults) == ScreenSetup())
        #expect(ScreenButton(name: "deck:") == nil && ScreenButton(name: "teleport") == nil)
        #expect(ScreenButton.ready.allSatisfy { ScreenButton(name: $0.name) == $0 })
    }
}
