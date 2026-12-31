// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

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
        let run = Task { await model.run(node) }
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

    @Test("a no on the PC says so, until it's asked again")
    func declined() async {
        let node = PreviewNode()
        node.screens.withLock { $0.errors["screen"] = .Denied }
        let model = PcScreenModel(pcID: PreviewModel.studio)
        let run = Task { await model.run(node) }
        await eventually { model.trouble == .notAllowed }
        model.video.take(.pcMirrorRefused(id: PreviewModel.studio))
        await eventually { model.trouble == .declined }
        #expect(model.trouble == .declined)
        model.tryAgain()
        #expect(model.trouble != .declined)
        run.cancel()
        await run.value
    }

    private func calls(_ node: PreviewNode) -> [String] { node.screens.withLock { $0.calls } }

    private func send(to model: PcScreenModel) {
        for event in PreviewPicture.events(pc: PreviewModel.studio, display: nil, isWindow: false) { model.video.take(event) }
    }

    @MainActor private final class Watch {
        var now = ContinuousClock.now
        func pass(_ time: Duration) { now += time }
    }

    /// The PC is on this network or not, and the page has looked at least once since.
    private func put(_ node: PreviewNode, near: Bool?) async {
        node.screens.withLock { $0.isNear = near }
        await looked(node)
    }

    /// The second look from now on began after everything that was set before.
    private func looked(_ node: PreviewNode) async {
        let before = node.screens.withLock { $0.looks }
        await eventually { node.screens.withLock { $0.looks } >= before + 2 }
        #expect(node.screens.withLock { $0.looks } >= before + 2)
    }

    @Test("a PC that's reached over the internet isn't asked for anything, and the line comes after two seconds", arguments: [
        PcScreenModel.Source.screen, .window(id: "w1", title: "Notes"), .camera,
    ])
    func awayFromTheStart(source: PcScreenModel.Source) async {
        let (node, clock) = (PreviewNode(), Watch())
        node.screens.withLock { $0.isNear = false }
        let model = PcScreenModel(pcID: PreviewModel.studio, source: source, now: { clock.now })
        let run = Task { await model.run(node) }
        await looked(node)
        #expect(model.trouble == nil && model.isAway && !model.isNear, "it waits first")
        clock.pass(.milliseconds(1900))
        await looked(node)
        #expect(model.trouble == nil && model.isAway)
        clock.pass(.milliseconds(100))
        await looked(node)
        #expect(model.trouble == .away && !model.isNear && !model.takesInput)
        model.tryAgain()
        model.show(display: 2)
        model.setSound(true)
        await model.readPreviews()
        run.cancel()
        await run.value
        #expect(calls(node).isEmpty && model.displays.isEmpty)
    }

    @Test("a connection that finds the short way in time shows no line, and one look at another way starts the wait over")
    func shortWayInTime() async {
        let (node, clock) = (PreviewNode(), Watch())
        node.screens.withLock { $0.isNear = false }
        let model = PcScreenModel(pcID: PreviewModel.studio, now: { clock.now })
        let run = Task { await model.run(node) }
        await looked(node)
        clock.pass(.milliseconds(1500))
        await looked(node)
        #expect(model.trouble == nil && calls(node).isEmpty)
        await put(node, near: nil)
        await put(node, near: false)
        clock.pass(.milliseconds(1500))
        await looked(node)
        #expect(model.trouble == nil && calls(node).isEmpty, "not two seconds in a row")
        await put(node, near: true)
        await eventually { calls(node).contains("screen") }
        #expect(calls(node).contains("screen") && model.isNear && !model.isAway && model.trouble == nil)
        run.cancel()
        await run.value
    }

    @Test("away and back while it runs: it stops at once, the line comes later, and it starts by itself")
    func awayAndBack() async {
        let (node, clock) = (PreviewNode(), Watch())
        let model = PcScreenModel(pcID: PreviewModel.studio, now: { clock.now })
        let run = Task { await model.run(node) }
        await eventually { calls(node) == ["screen"] }
        send(to: model)
        await eventually { model.size != nil }
        #expect(model.size != nil && model.trouble == nil && model.isNear)

        await put(node, near: false)
        await eventually { calls(node).last == "screen stop" }
        #expect(calls(node).last == "screen stop" && model.video.isPaused)
        #expect(!model.isNear && model.isAway && !model.isShowing && !model.takesInput && model.size == nil)
        #expect(model.trouble == nil, "the line waits")
        // What was on its way still.
        send(to: model)
        await looked(node)
        #expect(!model.isShowing && model.size == nil)
        clock.pass(PcScreenModel.patience)
        await looked(node)
        #expect(model.trouble == .away)

        await put(node, near: true)
        await eventually { calls(node).filter { $0 == "screen" }.count == 2 }
        #expect(calls(node).filter { $0 == "screen" }.count == 2)
        #expect(model.trouble == nil && !model.isAway && !model.video.isPaused)
        send(to: model)
        await eventually { model.size != nil }
        #expect(model.size != nil)
        run.cancel()
        await run.value
    }

    @Test("while the way isn't known yet it waits, and one that runs goes on")
    func notKnownYet() async {
        let node = PreviewNode()
        node.screens.withLock { $0.isNear = nil }
        let model = PcScreenModel(pcID: PreviewModel.studio)
        let run = Task { await model.run(node) }
        await looked(node)
        #expect(calls(node).isEmpty && model.trouble == nil && !model.isNear && !model.isAway)
        node.screens.withLock { $0.isNear = true }
        await eventually { calls(node).contains("screen") }
        #expect(calls(node).contains("screen") && model.isNear)
        await put(node, near: nil)
        #expect(model.isNear && model.trouble == nil && !calls(node).contains("screen stop"))
        run.cancel()
        await run.value
    }

    @Test("what a player on the PC plays comes from anywhere", arguments: [false, nil])
    func playerFromAnywhere(isNear: Bool?) async {
        let node = PreviewNode()
        node.screens.withLock { $0.isNear = isNear }
        let model = PcScreenModel(pcID: PreviewModel.studio, source: .player("p1"))
        let run = Task { await model.run(node, overInternet: true) }
        await eventually { calls(node).contains("screen") }
        try? await Task.sleep(for: .milliseconds(700))
        #expect(calls(node).contains("screen") && !calls(node).contains("screen stop") && model.trouble == nil)
        run.cancel()
        await run.value
    }
}
