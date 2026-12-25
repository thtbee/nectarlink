// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    @Test func onlyWhatsShownIsTaken() {
        let picture = Size(width: 1206, height: 2622)
        // It fills the picture, said in pixels or in points.
        #expect(MirrorShape.content(CGRect(x: 0, y: 0, width: 1206, height: 2622), scale: 3, in: picture) == nil)
        #expect(MirrorShape.content(CGRect(x: 0, y: 0, width: 402, height: 874), scale: 3, in: picture) == nil)
        // Turned, it lies between two dark bars.
        let band = CGRect(x: 0, y: 1032, width: 1206, height: 555)
        #expect(MirrorShape.content(band, scale: 1, in: picture) == band)
        #expect(MirrorShape.content(CGRect(x: 0, y: 344, width: 402, height: 185), scale: 3, in: picture) == band)
        // Anything that makes no sense is left alone: the whole picture then.
        #expect(MirrorShape.content(CGRect(x: 10, y: 10, width: 50, height: 50), scale: 3, in: picture) == nil)
        #expect(MirrorShape.content(CGRect(x: 900, y: 0, width: 1206, height: 555), scale: 1, in: picture) == nil)
        #expect(MirrorShape.content(.zero, scale: 1, in: picture) == nil)
        #expect(MirrorShape.turn(for: .right) == 90 && MirrorShape.turn(for: .left) == 270 && MirrorShape.turn(for: .up) == 0)
    }

    @Test func wholePicturesAreAskedForTwiceASecondAtMost() {
        var asks = KeyframeAsks()
        let now = ContinuousClock.now
        let answers = [0, 499, 500, 999, 1000].map { asks.take(at: now + .milliseconds($0)) }
        #expect(answers == [true, false, true, false, true])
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

    struct TimedOut: Error { let what: String }

    func wait(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<500 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        throw TimedOut(what: what)
    }

    @Test(.timeLimit(.minutes(1))) func aPCGetsTheFormatThenAWholePictureThenChanges() async throws {
        let stream = FakeStream()
        let pipeline = MirrorPipeline(video: stream, sound: nil, maxSize: 1920, fps: 30, bitrate: 2_000_000) { _ in }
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
        let pipeline = MirrorPipeline(video: stream, sound: nil, maxSize: 1920, fps: 30, bitrate: 2_000_000) { _ in }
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
        let pipeline = MirrorPipeline(video: stream, sound: nil, maxSize: 1920, fps: 30, bitrate: 2_000_000) { _ in }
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

    /// The brightness in the middle and near the corners.
    static func shades(_ picture: CVPixelBuffer) throws -> [Int] {
        CVPixelBufferLockBaseAddress(picture, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(picture, .readOnly) }
        let base = try #require(CVPixelBufferGetBaseAddressOfPlane(picture, 0)).assumingMemoryBound(to: UInt8.self)
        let row = CVPixelBufferGetBytesPerRowOfPlane(picture, 0)
        let width = CVPixelBufferGetWidth(picture), height = CVPixelBufferGetHeight(picture)
        return [(width / 2, height / 2), (24, 24), (width - 24, height - 24)].map { Int(base[$0.1 * row + $0.0]) }
    }

    @Test func aPictureIsCutScaledAndTurned() throws {
        let pipeline = MirrorPipeline(video: FakeStream(), sound: nil, maxSize: 640, fps: 30, bitrate: 2_000_000) { _ in }
        func size(_ picture: CVPixelBuffer) -> Size { Size(width: CVPixelBufferGetWidth(picture), height: CVPixelBufferGetHeight(picture)) }
        let large = try Self.picture(Size(width: 640, height: 1280), shade: 120)
        let scaled = try #require(pipeline.prepared(large, orientation: .up, content: nil))
        #expect(size(scaled) == Size(width: 320, height: 640))
        for shade in try Self.shades(scaled) { #expect(abs(shade - 120) < 8) }
        let turned = try #require(pipeline.prepared(large, orientation: .right, content: nil))
        #expect(size(turned) == Size(width: 640, height: 320))

        // A bright band between dark bars: only the band is left.
        let barred = try Self.picture(Size(width: 640, height: 1280), shade: 20)
        CVPixelBufferLockBaseAddress(barred, [])
        let base = try #require(CVPixelBufferGetBaseAddressOfPlane(barred, 0)), row = CVPixelBufferGetBytesPerRowOfPlane(barred, 0)
        memset(base + 480 * row, 200, 320 * row)
        CVPixelBufferUnlockBaseAddress(barred, [])
        let band = try #require(pipeline.prepared(barred, orientation: .up, content: CGRect(x: 0, y: 480, width: 640, height: 320)))
        #expect(size(band) == Size(width: 640, height: 320))
        for shade in try Self.shades(band) { #expect(abs(shade - 200) < 8) }
    }

    @Test func aPictureInColorsBecomesWhatThePCReads() throws {
        var made: CVPixelBuffer?
        CVPixelBufferCreate(
            nil, 320, 640, kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any]()] as CFDictionary, &made
        )
        let white = try #require(made)
        CVPixelBufferLockBaseAddress(white, [])
        let base = try #require(CVPixelBufferGetBaseAddress(white))
        memset(base, 255, CVPixelBufferGetBytesPerRow(white) * 640)
        CVPixelBufferUnlockBaseAddress(white, [])
        let pipeline = MirrorPipeline(video: FakeStream(), sound: nil, maxSize: 1920, fps: 30, bitrate: 2_000_000) { _ in }
        let picture = try #require(pipeline.prepared(white, orientation: .up, content: nil))
        #expect(CVPixelBufferGetPixelFormatType(picture) == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)
        // White is 235 in video, not 255.
        for shade in try Self.shades(picture) { #expect(abs(shade - 235) < 6) }
    }

    @Test(.timeLimit(.minutes(1))) func moreThanThePCWantsIsLeftOutButNeverTheLast() async throws {
        let stream = FakeStream()
        let pipeline = MirrorPipeline(video: stream, sound: nil, maxSize: 1920, fps: 10, bitrate: 2_000_000) { _ in }
        for number in 0..<4 {
            let picture = try Self.picture(Size(width: 320, height: 640), shade: UInt8(40 + number * 40))
            pipeline.queue.sync { pipeline.show(picture, at: CMTime(value: CMTimeValue(number), timescale: 100)) }
        }
        try await wait("the first and the last") { stream.packets.withLock { $0.count } >= 3 }
        try await Task.sleep(for: .milliseconds(200))
        let packets = stream.packets.withLock { $0 }
        #expect(packets.map(\.kind) == [.config, .keyframe, .frame])
        #expect(packets.last?.timeUs == 30_000)
        pipeline.stop()
    }

    @Test(.timeLimit(.minutes(1))) func aPCThatWentAwayEndsItOnce() async throws {
        let stream = FakeStream()
        stream.answer.withLock { $0 = .closed }
        let ends = Mutex<[MirrorEndReason]>([])
        let pipeline = MirrorPipeline(video: stream, sound: nil, maxSize: 1920, fps: 30, bitrate: 2_000_000) { reason in ends.withLock { $0.append(reason) } }
        let picture = try Self.picture(Size(width: 320, height: 640), shade: 60)
        for number in 0..<3 { pipeline.queue.sync { pipeline.show(picture, at: CMTime(value: CMTimeValue(number), timescale: 30)) } }
        try await Task.sleep(for: .milliseconds(200))
        #expect(ends.withLock { $0 } == [.stoppedByViewer])
        pipeline.stop()
    }
}
