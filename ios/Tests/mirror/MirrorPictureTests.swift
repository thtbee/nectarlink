// SPDX-License-Identifier: GPL-3.0-or-later
import CoreMedia
import CoreVideo
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

@Suite("Mirror picture")
struct MirrorPictureTests {
    typealias Size = MirrorShape.Size

    @Test func theLongerSideFitsAndTheShapeStays() {
        #expect(MirrorShape.fit(Size(width: 1206, height: 2622), limit: 1600) == Size(width: 720, height: 1600))
        #expect(MirrorShape.fit(Size(width: 2622, height: 1206), limit: 1600) == Size(width: 1600, height: 720))
        // Never made larger, and always in blocks of 16.
        #expect(MirrorShape.fit(Size(width: 1206, height: 2622), limit: 9000) == Size(width: 1200, height: 2608))
        #expect(MirrorShape.fit(Size(width: 0, height: 5), limit: 1600).isValid)
        #expect(MirrorShape.fit(Size(width: 100, height: 4000), limit: 320).width >= 16)
    }

    @Test func aTurnedIPhoneIsNoticed() {
        let upright = Size(width: 720, height: 1600)
        #expect(!MirrorShape.isTurned(content: CGRect(x: 0, y: 0, width: 720, height: 1600), in: upright))
        #expect(MirrorShape.isTurned(content: CGRect(x: 0, y: 600, width: 720, height: 324), in: upright))
        #expect(MirrorShape.isTurned(content: CGRect(x: 600, y: 0, width: 324, height: 720), in: upright.turned))
        #expect(!MirrorShape.isTurned(content: .zero, in: upright))
        #expect(!MirrorShape.isTurned(content: CGRect(x: 0, y: 0, width: 500, height: 500), in: upright))
        #expect(MirrorShape.turn(for: .right) == 90 && MirrorShape.turn(for: .left) == 270 && MirrorShape.turn(for: .up) == 0)
    }

    @Test func wholePicturesAreAskedForTwiceASecondAtMost() {
        var asks = KeyframeAsks()
        let now = ContinuousClock.now
        #expect(asks.take(at: now))
        #expect(!asks.take(at: now + .milliseconds(499)))
        #expect(asks.take(at: now + .milliseconds(500)))
    }

    @Test func lengthsBecomeStartCodes() {
        #expect(H264.annexB(Data([0, 0, 0, 2, 0x65, 9, 0, 0, 0, 1, 0x41])) == Data([0, 0, 0, 1, 0x65, 9, 0, 0, 0, 1, 0x41]))
        #expect(H264.annexB(Data([0, 2, 0x65, 9]), lengthBytes: 2) == Data([0, 0, 0, 1, 0x65, 9]))
        // From the middle of other data, where indexes don't start at 0.
        #expect(H264.annexB(Data([7, 7, 0, 0, 0, 1, 0x65]).dropFirst(2)) == Data([0, 0, 0, 1, 0x65]))
    }

    @Test(arguments: [[], [0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 5, 1], [0, 0, 0, 1, 0x65, 0, 0], [255, 255, 255, 255, 1]] as [[UInt8]])
    func brokenDataIsNeverSent(bytes: [UInt8]) {
        #expect(H264.annexB(Data(bytes)) == nil)
    }

    @Test func soundIsCutIntoTenMilliseconds() {
        let left = [Float](repeating: 0.5, count: 1000), right = [Float](repeating: -1, count: 1000)
        let packets = SoundPackets.cut([left, right])
        #expect(packets.map(\.count) == [1920, 1920, 160])
        #expect(Array(packets[0].prefix(4)) == [0x00, 0x40, 0x01, 0x80])
        #expect(SoundPackets.interleaved([[2, -2, .nan]]) == Data([0xff, 0x7f, 0x01, 0x80, 0, 0]))
        #expect(SoundPackets.cut([]).isEmpty)
    }

    // MARK: Apple's encoder

    static func picture(_ size: Size, shade: UInt8) throws -> CVPixelBuffer {
        var made: CVPixelBuffer?
        CVPixelBufferCreate(
            nil, size.width, size.height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            [kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any]()] as CFDictionary, &made
        )
        let picture = try #require(made)
        CVPixelBufferLockBaseAddress(picture, [])
        defer { CVPixelBufferUnlockBaseAddress(picture, []) }
        for plane in 0..<2 {
            let base = try #require(CVPixelBufferGetBaseAddressOfPlane(picture, plane))
            memset(base, plane == 0 ? Int32(shade) : 128, CVPixelBufferGetBytesPerRowOfPlane(picture, plane) * CVPixelBufferGetHeightOfPlane(picture, plane))
        }
        return picture
    }

    func wait(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<500 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out: \(what)")
    }

    @Test(.timeLimit(.minutes(1))) func aPCGetsTheFormatThenAWholePictureThenChanges() async throws {
        let stream = FakeStream()
        let pipeline = MirrorPipeline(video: stream, sound: nil, fps: 30, bitrate: 2_000_000) { _ in }
        let size = Size(width: 320, height: 640)
        for number in 0..<5 {
            let picture = try Self.picture(size, shade: UInt8(40 + number * 30))
            pipeline.queue.sync { pipeline.show(picture, at: CMTime(value: CMTimeValue(number), timescale: 30)) }
        }
        try await wait("five pictures") { stream.packets.withLock { $0.count } >= 6 }
        let packets = stream.packets.withLock { $0 }
        #expect(packets[0].kind == .config)
        #expect(packets[0].data == mirrorConfig(width: 320, height: 640, session: 0))
        #expect(packets[1].kind == .keyframe)
        // The parameter sets come with it, so a PC can start from it.
        let kinds = H264.kinds(in: packets[1].data)
        #expect(kinds.contains(7) && kinds.contains(8) && kinds.contains(5))
        #expect(packets.dropFirst(2).allSatisfy { $0.kind == .frame && !H264.kinds(in: $0.data).contains(5) })
        let times = packets.dropFirst().map(\.timeUs)
        #expect(times == times.sorted() && Set(times).count == times.count)
        pipeline.stop()
    }

    @Test(.timeLimit(.minutes(1))) func aStillScreenStillAnswersAPCThatMissedSomething() async throws {
        let stream = FakeStream()
        let pipeline = MirrorPipeline(video: stream, sound: nil, fps: 30, bitrate: 2_000_000) { _ in }
        let picture = try Self.picture(Size(width: 320, height: 640), shade: 90)
        pipeline.queue.sync { pipeline.show(picture, at: CMClockGetTime(CMClockGetHostTimeClock())) }
        try await wait("the first") { stream.packets.withLock { $0.count } >= 2 }
        pipeline.requestWhole()
        try await wait("another whole one") { stream.packets.withLock { $0.filter { $0.kind == .keyframe }.count } >= 2 }
        // Asked again at once, it comes a little later, and only once.
        pipeline.requestWhole()
        pipeline.requestWhole()
        try await wait("a third") { stream.packets.withLock { $0.filter { $0.kind == .keyframe }.count } >= 3 }
        try await Task.sleep(for: .milliseconds(700))
        #expect(stream.packets.withLock { $0.filter { $0.kind == .keyframe }.count } == 3)
        pipeline.stop()
    }

    @Test(.timeLimit(.minutes(1))) func aTurnedPictureComesWithItsNewFormat() async throws {
        let stream = FakeStream()
        let pipeline = MirrorPipeline(video: stream, sound: nil, fps: 30, bitrate: 2_000_000) { _ in }
        let upright = try Self.picture(Size(width: 320, height: 640), shade: 60)
        pipeline.queue.sync {
            pipeline.show(upright, at: CMTime(value: 1, timescale: 30))
            pipeline.show(upright, at: CMTime(value: 2, timescale: 30), orientation: .right)
        }
        try await wait("both") { stream.packets.withLock { $0.count } >= 4 }
        let packets = stream.packets.withLock { $0 }
        #expect(packets.map(\.kind) == [.config, .keyframe, .config, .keyframe])
        #expect(packets[2].data == mirrorConfig(width: 640, height: 320, session: 0))
        pipeline.stop()
    }

    @Test(.timeLimit(.minutes(1))) func aPCThatWentAwayEndsItOnce() async throws {
        let stream = FakeStream()
        stream.answer.withLock { $0 = .closed }
        let ends = Mutex<[MirrorEndReason]>([])
        let pipeline = MirrorPipeline(video: stream, sound: nil, fps: 30, bitrate: 2_000_000) { reason in ends.withLock { $0.append(reason) } }
        let picture = try Self.picture(Size(width: 320, height: 640), shade: 60)
        for number in 0..<3 { pipeline.queue.sync { pipeline.show(picture, at: CMTime(value: CMTimeValue(number), timescale: 30)) } }
        try await Task.sleep(for: .milliseconds(200))
        #expect(ends.withLock { $0 } == [.stoppedByViewer])
        pipeline.stop()
    }
}
