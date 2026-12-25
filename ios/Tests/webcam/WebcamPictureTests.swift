// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import CoreVideo
import Foundation
import NectarlinkCore
import Synchronization
import Testing
@testable import NectarLink

/// The way from a camera's picture to the PC, with Apple's own encoder.
@Suite("Webcam pictures")
struct WebcamPictureTests {
    @Test func eachPictureBeginsWithItsMark() throws {
        let body = Data([0, 0, 0, 2, 0x65, 7]), sets = Data([0, 0, 0, 1, 0x67, 1])
        let mark = Data([0, 0, 0, 1, 9, 0xf0]), part = Data([0, 0, 0, 1, 0x65, 7])
        #expect(WebcamPacket.picture(body, lengthBytes: 4, sets: sets, .h264) == mark + sets + part)
        #expect(WebcamPacket.picture(body, lengthBytes: 4, sets: nil, .h264) == mark + part)
        // An encoder that writes it itself: still only one.
        #expect(WebcamPacket.picture(Data([0, 0, 0, 2, 9, 0xf0]) + body, lengthBytes: 4, sets: sets, .h264) == mark + sets + part)
        let hevcMark = Data([0, 0, 0, 1, 0x46, 1, 0x50])
        #expect(
            WebcamPacket.picture(Data([0, 0, 0, 3, 0x46, 1, 0x50, 0, 0, 0, 2, 0x26, 1]), lengthBytes: 4, sets: nil, .h265)
                == hevcMark + Data([0, 0, 0, 1, 0x26, 1])
        )
        #expect(WebcamPacket.picture(Data([0, 0, 0, 9, 1]), lengthBytes: 4, sets: nil, .h264) == nil)
        #expect(WebcamPacket.picture(Data(), lengthBytes: 4, sets: sets, .h264) == nil)
    }

    private final class Sink: MirrorStream, @unchecked Sendable {
        let packets = Mutex<[(kind: VideoPacketKind, data: Data)]>([])
        let answer = Mutex<MirrorSendResult>(.queued)
        convenience init() { self.init(noHandle: .init()) }
        override func send(kind: VideoPacketKind, timeUs: UInt64, data: Data) -> MirrorSendResult {
            packets.withLock { $0.append((kind, data)) }
            return answer.withLock { $0 }
        }
        override func end() {}
        override func endBecause(reason: MirrorEndReason) {}
        var kinds: [VideoPacketKind] { packets.withLock { $0.map(\.kind) } }
    }

    private static func picture(_ width: Int, _ height: Int) throws -> CVPixelBuffer {
        var made: CVPixelBuffer?
        CVPixelBufferCreate(
            nil, width, height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            [kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any]()] as CFDictionary, &made
        )
        let picture = try #require(made)
        CVPixelBufferLockBaseAddress(picture, [])
        defer { CVPixelBufferUnlockBaseAddress(picture, []) }
        for plane in 0..<2 {
            let base = try #require(CVPixelBufferGetBaseAddressOfPlane(picture, plane))
            memset(base, plane == 0 ? 150 : 128, CVPixelBufferGetBytesPerRowOfPlane(picture, plane) * CVPixelBufferGetHeightOfPlane(picture, plane))
        }
        return picture
    }

    private static func show(_ pipeline: WebcamPipeline, _ picture: CVPixelBuffer, from: Int, count: Int = 8) {
        nonisolated(unsafe) let picture = picture
        pipeline.queue.sync {
            for number in from..<(from + count) { pipeline.show(picture, at: CMTime(value: Int64(number), timescale: 30)) }
        }
    }

    private static func until(_ what: String, _ done: () -> Bool) async throws {
        for _ in 0..<500 {
            if done() { return }
            try await Task.sleep(for: .milliseconds(10))
        }
        Issue.record("timed out: \(what)")
    }

    private static func pipeline(_ sink: Sink, _ codec: WebcamPacket.Codec, over: @escaping @Sendable (WebcamPipeline.End) -> Void = { _ in }) -> WebcamPipeline {
        WebcamPipeline(stream: sink, codec: codec, setting: .init(choice: WebcamChoice(size: .p720), largest: .p1080), began: {}, over: over)
    }

    @Test func theFormatComesFirstThenAWholePicture() async throws {
        let sink = Sink(), pipeline = Self.pipeline(sink, .h264)
        Self.show(pipeline, try Self.picture(1280, 720), from: 0)
        try await Self.until("pictures") { sink.kinds.count >= 5 }
        pipeline.stop()
        let packets = sink.packets.withLock { $0 }
        #expect(packets[0].kind == .config && packets[1].kind == .keyframe)
        #expect(packets.dropFirst(2).allSatisfy { $0.kind == .frame })
        #expect(Array(H264.kinds(in: packets[1].data).prefix(3)) == [9, 7, 8], "mark, then both parameter sets")
        let expected = webcamConfigPicture(
            codec: "h264", width: 1280, height: 720, camera: "back", fps: 30, maxHeight: 1080, pictureX: 0, pictureY: 0, pictureWidth: 0, pictureHeight: 0
        )
        #expect(packets[0].data == expected)
    }

    /// Held upright: the frame keeps its shape, and the PC hears where the picture is in it.
    @Test func turningTellsThePCWhereThePictureIs() async throws {
        let sink = Sink(), pipeline = Self.pipeline(sink, .h264)
        Self.show(pipeline, try Self.picture(1280, 720), from: 0, count: 3)
        Self.show(pipeline, try Self.picture(720, 1280), from: 3, count: 3)
        try await Self.until("both") { sink.kinds.filter { $0 == .keyframe }.count >= 2 }
        pipeline.stop()
        let packets = sink.packets.withLock { $0 }
        let formats = packets.indices.filter { packets[$0].kind == .config }
        #expect(formats.count == 2)
        #expect(packets[try #require(formats.last) + 1].kind == .keyframe)
        let box = WebcamFrame(size: .p720, sourceWidth: 720, sourceHeight: 1280).picture
        #expect(packets[try #require(formats.last)].data == webcamConfigPicture(
            codec: "h264", width: 1280, height: 720, camera: "back", fps: 30, maxHeight: 1080, pictureX: UInt32(box.minX), pictureY: 0,
            pictureWidth: UInt32(box.width), pictureHeight: 720
        ))
    }

    @Test func anotherSizeGoesOnInTheSameStream() async throws {
        let sink = Sink(), pipeline = Self.pipeline(sink, .h264)
        Self.show(pipeline, try Self.picture(1280, 720), from: 0, count: 3)
        pipeline.change(.init(choice: WebcamChoice(side: .front, size: .p1080), largest: .p1080))
        Self.show(pipeline, try Self.picture(1920, 1080), from: 3, count: 3)
        try await Self.until("both") { sink.kinds.filter { $0 == .keyframe }.count >= 2 }
        pipeline.stop()
        #expect(sink.kinds.filter { $0 == .config }.count == 2)
    }

    /// H.265 where there's an encoder for it, and H.264 by itself where there isn't.
    @Test func theOtherCodecOrTheOneEveryPCHas() async throws {
        let sink = Sink(), pipeline = Self.pipeline(sink, .h265)
        for round in 0..<6 { Self.show(pipeline, try Self.picture(1280, 720), from: round * 5, count: 5) }
        try await Self.until("a whole picture") { sink.kinds.contains(.keyframe) }
        pipeline.stop()
        let packets = sink.packets.withLock { $0 }
        let first = try #require(packets.first { $0.kind == .keyframe }).data
        #expect(first.starts(with: WebcamPacket.mark(.h265)) || first.starts(with: WebcamPacket.mark(.h264)))
    }

    @Test func aPCThatDoesntListenEndsIt() async throws {
        let sink = Sink(), ends = Mutex<[WebcamPipeline.End]>([])
        sink.answer.withLock { $0 = .closed }
        let pipeline = Self.pipeline(sink, .h264) { end in ends.withLock { $0.append(end) } }
        Self.show(pipeline, try Self.picture(1280, 720), from: 0)
        try await Self.until("ended") { !ends.withLock { $0.isEmpty } }
        pipeline.stop()
        #expect(ends.withLock { $0 } == [.closed])
        #expect(sink.kinds == [.config])
    }
}
