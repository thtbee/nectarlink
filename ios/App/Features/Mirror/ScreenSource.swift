// SPDX-License-Identifier: GPL-3.0-or-later
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
import NectarlinkCore
import ScreenCaptureKit
import os

/// Where the pictures come from: iOS's own screen capture, or a made-up one in tests.
@MainActor
protocol ScreenSource: AnyObject {
    /// Whether this iPhone can show its screen at all.
    var isAvailable: Bool { get }
    /// Shows Apple's question what to share. False when the user closes it.
    func choose() async throws -> Bool
    /// Starts what was chosen. `ended` is called at most once, when it stops by itself.
    func start(_ request: MirrorRequest, into pipeline: MirrorPipeline, ended: @escaping @MainActor (ScreenEnd) -> Void) async throws
    func stop() async
}

enum ScreenEnd: Equatable, Sendable {
    /// The user stopped it in iOS's own display.
    case byUser
    case bySystem
    case failed
}

/// What a PC asked for.
struct MirrorRequest: Equatable, Sendable {
    var pc: String
    var maxSize: Int
    var fps: Int
    var bitrate: Int
    var sound: Bool

    init(pc: String, maxSize: Int = 1920, fps: Int = 60, bitrate: Int = 8_000_000, sound: Bool = false) {
        self.pc = pc
        // A newer PC can ask for more than any iPhone has, and a broken one for nothing.
        self.maxSize = min(max(maxSize, 320), 4096)
        self.fps = min(max(fps, 5), 60)
        self.bitrate = min(max(bitrate, 500_000), 60_000_000)
        self.sound = sound
    }

    init(pc: String, _ options: MirrorOptions) {
        self.init(
            pc: pc, maxSize: Int(options.maxSize), fps: Int(options.fps), bitrate: Int(options.bitrate), sound: options.audio
        )
    }

    /// The whole screen is all an iPhone has to offer: no app in a window of its own, and no
    /// sound without the picture.
    static func canTake(_ options: MirrorOptions) -> Bool {
        options.session == 0 && options.app == nil && !options.soundOnly
    }
}

/// ScreenCaptureKit, on iOS 27 and later. Apple's picker is always shown first, and iOS shows
/// all the while that the screen is being shared.
@available(iOS 27, *)
@MainActor
final class SystemScreenSource: NSObject, ScreenSource {
    enum Failure: Error { case nothingChosen, busy }

    private var filter: SCContentFilter?
    private var stream: SCStream?
    private var receiver: Receiver?
    private var choosing: CheckedContinuation<SCContentFilter?, any Error>?
    private static let log = Logger(subsystem: "app.nectarlink", category: "mirror")

    var isAvailable: Bool { SCContentSharingPicker.shared.isAvailable }

    func choose() async throws -> Bool {
        guard choosing == nil else { throw Failure.busy }
        let picker = SCContentSharingPicker.shared
        var configuration = SCContentSharingPickerConfiguration()
        // Only the screen and its sound: the microphone is never part of this.
        configuration.showsMicrophoneControl = false
        configuration.showsCameraControl = false
        picker.defaultConfiguration = configuration
        picker.add(self)
        picker.isActive = true
        defer { picker.remove(self) }
        filter = try await withCheckedThrowingContinuation { continuation in
            choosing = continuation
            picker.present()
        }
        if filter == nil { picker.isActive = false }
        return filter != nil
    }

    func start(_ request: MirrorRequest, into pipeline: MirrorPipeline, ended: @escaping @MainActor (ScreenEnd) -> Void) async throws {
        guard let filter else { throw Failure.nothingChosen }
        let scale = Double(filter.pointPixelScale)
        let pixels = MirrorShape.Size(
            width: Int((filter.contentRect.width * scale).rounded()), height: Int((filter.contentRect.height * scale).rounded())
        )
        let size = MirrorShape.fit(pixels, limit: request.maxSize)
        let receiver = Receiver(pipeline: pipeline, size: size) { [weak self] size in
            Task { @MainActor in await self?.reshape(to: size, for: request) }
        } ended: { end in
            Task { @MainActor in ended(end) }
        }
        let stream = SCStream(filter: filter, configuration: Self.configuration(size, for: request), delegate: receiver)
        try stream.addStreamOutput(receiver, type: .screen, sampleHandlerQueue: pipeline.queue)
        if request.sound { try stream.addStreamOutput(receiver, type: .audio, sampleHandlerQueue: pipeline.queue) }
        self.receiver = receiver
        self.stream = stream
        do {
            try await stream.startCapture()
        } catch {
            Self.log.error("capture didn't start: \((error as NSError).code, privacy: .public)")
            clear()
            throw error
        }
    }

    func stop() async {
        let stream = stream
        clear()
        // It may have ended by itself already.
        try? await stream?.stopCapture()
    }

    private func clear() {
        receiver?.isDone = true
        stream = nil
        receiver = nil
        filter = nil
        SCContentSharingPicker.shared.isActive = false
    }

    /// The iPhone was turned, so the picture gets the other shape.
    private func reshape(to size: MirrorShape.Size, for request: MirrorRequest) async {
        do {
            try await stream?.updateConfiguration(Self.configuration(size, for: request))
        } catch {
            // It goes on in the old shape, between two dark bars.
            Self.log.notice("the picture kept its shape: \((error as NSError).code, privacy: .public)")
        }
    }

    private static func configuration(_ size: MirrorShape.Size, for request: MirrorRequest) -> SCStreamConfiguration {
        let configuration = SCStreamConfiguration()
        configuration.width = size.width
        configuration.height = size.height
        configuration.scalesToFit = true
        configuration.preservesAspectRatio = true
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(request.fps))
        configuration.queueDepth = 4
        // What the encoder and the protocol want: BT.709, limited range.
        configuration.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        configuration.colorMatrix = kCVImageBufferYCbCrMatrix_ITU_R_709_2
        configuration.capturesAudio = request.sound
        if request.sound {
            configuration.sampleRate = 48_000
            configuration.channelCount = 2
            // NectarLink plays the PC's sound. Sent back, it would go round and round.
            configuration.excludesCurrentProcessAudio = true
        }
        return configuration
    }

    /// Takes iOS's pictures on the pipeline's queue.
    private final class Receiver: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
        private let pipeline: MirrorPipeline
        /// Only on the pipeline's queue.
        private var size: MirrorShape.Size
        private let turned: @Sendable (MirrorShape.Size) -> Void
        private let ended: @Sendable (ScreenEnd) -> Void
        private let done = OSAllocatedUnfairLock(initialState: false)

        /// Stopped on purpose: what iOS says about it afterwards is no news.
        var isDone: Bool {
            get { done.withLock { $0 } }
            set { done.withLock { $0 = newValue } }
        }

        init(
            pipeline: MirrorPipeline, size: MirrorShape.Size, turned: @escaping @Sendable (MirrorShape.Size) -> Void,
            ended: @escaping @Sendable (ScreenEnd) -> Void
        ) {
            self.pipeline = pipeline
            self.size = size
            self.turned = turned
            self.ended = ended
        }

        func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
            guard !isDone, CMSampleBufferIsValid(sample) else { return }
            switch type {
            case .screen: show(sample)
            case .audio: pipeline.play(sample)
            default: break
            }
        }

        private func show(_ sample: CMSampleBuffer) {
            let about = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first ?? [:]
            // While nothing moves, or the screen is off, there's no picture in it.
            if let raw = about[.status] as? Int, let status = SCFrameStatus(rawValue: raw), status != .complete, status != .started { return }
            guard let picture = CMSampleBufferGetImageBuffer(sample) else { return }
            if let place = (about[.contentRect] as? NSDictionary).flatMap({ CGRect(dictionaryRepresentation: $0 as CFDictionary) }),
               MirrorShape.isTurned(content: place, in: size) {
                size = size.turned
                turned(size)
            }
            let orientation = (about[.videoOrientation] as? UInt32).flatMap(CGImagePropertyOrientation.init(rawValue:)) ?? .up
            pipeline.show(picture, at: CMSampleBufferGetPresentationTimeStamp(sample), orientation: orientation)
        }

        func stream(_ stream: SCStream, didStopWithError error: any Error) {
            guard !isDone else { return }
            isDone = true
            switch SCStreamError.Code(rawValue: (error as NSError).code) {
            case .userStopped: ended(.byUser)
            case .systemStoppedStream: ended(.bySystem)
            default: ended(.failed)
            }
        }
    }
}

@available(iOS 27, *)
extension SystemScreenSource: SCContentSharingPickerObserver {
    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didUpdateWith filter: SCContentFilter, for stream: SCStream?) {
        nonisolated(unsafe) let filter = filter
        Task { @MainActor in chosen(.success(filter)) }
    }

    nonisolated func contentSharingPicker(_ picker: SCContentSharingPicker, didCancelFor stream: SCStream?) {
        Task { @MainActor in chosen(.success(nil)) }
    }

    nonisolated func contentSharingPickerStartDidFailWithError(_ error: any Error) {
        Task { @MainActor in chosen(.failure(error)) }
    }

    private func chosen(_ result: Result<SCContentFilter?, any Error>) {
        choosing?.resume(with: result)
        choosing = nil
    }
}

/// An iPhone before iOS 27: an app can't capture the whole screen by itself there.
@MainActor
final class NoScreenSource: ScreenSource {
    var isAvailable: Bool { false }
    func choose() async throws -> Bool { false }
    func start(_ request: MirrorRequest, into pipeline: MirrorPipeline, ended: @escaping @MainActor (ScreenEnd) -> Void) async throws {}
    func stop() async {}
}
