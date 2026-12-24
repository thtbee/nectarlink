// SPDX-License-Identifier: GPL-3.0-or-later

import AVFoundation
import CoreMedia
import Foundation
import NectarlinkCore
import Testing
import VideoToolbox
@testable import NectarLink

/// H.264 as a PC sends it, through Apple's own decoder.
@Suite("The PC's video on iOS")
@MainActor
struct PcScreenVideoTests {
    @Test("a PC's picture is taken by Apple's decoder, at its size")
    func decodes() throws {
        let data = try #require(PreviewPicture.encoded(CGSize(width: 640, height: 368), seed: 1))
        var format: CMVideoFormatDescription?
        let sample = try #require(ScreenVideo.sample(data, isWhole: true, codec: .h264, format: &format))
        let size = CMVideoFormatDescriptionGetDimensions(try #require(format))
        #expect(size.width == 640 && size.height == 368)

        var made: VTDecompressionSession?
        #expect(VTDecompressionSessionCreate(
            allocator: nil, formatDescription: try #require(format), decoderSpecification: nil, imageBufferAttributes: nil, outputCallback: nil, decompressionSessionOut: &made
        ) == noErr)
        let session = try #require(made)
        defer { VTDecompressionSessionInvalidate(session) }
        var decoded: (width: Int, height: Int)?
        let status = VTDecompressionSessionDecodeFrame(session, sampleBuffer: sample, flags: [], infoFlagsOut: nil) { status, _, picture, _, _ in
            guard status == noErr, let picture else { return }
            decoded = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture))
        }
        VTDecompressionSessionWaitForAsynchronousFrames(session)
        #expect(status == noErr)
        #expect(decoded?.width == 640 && decoded?.height == 368)
    }

    @Test("nothing that isn't a picture gets to the decoder")
    func broken() {
        var format: CMVideoFormatDescription?
        #expect(ScreenVideo.sample(Data([1, 2, 3]), isWhole: true, codec: .h264, format: &format) == nil)
        #expect(ScreenVideo.sample(Data([0, 0, 0, 1, 0x65, 1, 2, 3]), isWhole: true, codec: .h264, format: &format) == nil, "no parameters yet")
        #expect(format == nil)
    }

    @Test("a video file on the PC plays through Apple's player, read from there in pieces")
    func file() async throws {
        let movie = try await PreviewPicture.movie(CGSize(width: 320, height: 240))
        let node = PreviewNode()
        node.screens.withLock { $0.movie = movie }
        let loader = PCFileLoader(WatchFileOffer(name: "Bees.mp4", size: UInt64(movie.count), positionMs: 0), node: node, pc: PreviewModel.studio)
        defer { loader.close() }
        let asset = loader.asset()
        #expect(try await asset.load(.isPlayable))
        #expect(try await asset.load(.duration).seconds > 0.8)
        let track = try #require(try await asset.loadTracks(withMediaType: .video).first)
        #expect(try await track.load(.naturalSize) == CGSize(width: 320, height: 240))
        #expect(node.screens.withLock { $0.calls.contains("file") })
    }

    @MainActor private final class Work { var isDone = false }

    @Test("a report goes on when iOS doesn't answer in time, and at once when it does")
    func reportNeverHangs() async {
        let clock = ContinuousClock()
        let late = await clock.measure { await ReportFacts.waiting(atMost: .milliseconds(200)) { try? await Task.sleep(for: .seconds(30)) } }
        #expect(late < .seconds(5))
        let work = Work()
        let quick = await clock.measure { await ReportFacts.waiting(atMost: .seconds(30)) { work.isDone = true } }
        #expect(work.isDone && quick < .seconds(5))
    }

    private func eventually(_ done: () -> Bool) async {
        for _ in 0..<100 where !done() { try? await Task.sleep(for: .milliseconds(20)) }
    }

    @Test("refused at first, the PC's screen shows once it's allowed there")
    func allowedLater() async throws {
        let node = PreviewNode()
        node.screens.withLock { $0.errors["screen"] = .Denied }
        let model = PcScreenModel(pcID: PreviewModel.studio)
        let run = Task { await model.run(node, overInternet: false) }
        await eventually { model.trouble == .notAllowed }
        #expect(model.trouble == .notAllowed)
        #expect(!model.takesInput)
        for event in PreviewPicture.events(pc: PreviewModel.studio, display: nil, isWindow: false) { model.video.take(event) }
        await eventually { model.trouble == nil }
        #expect(model.trouble == nil)
        #expect(model.size == CGSize(width: 1280, height: 720))
        run.cancel()
        await run.value
        await eventually { node.screens.withLock { $0.calls.contains("screen stop") } }
        #expect(node.screens.withLock { $0.calls.last } == "screen stop")
    }
}
