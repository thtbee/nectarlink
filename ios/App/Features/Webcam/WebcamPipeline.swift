// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import CoreVideo
import Foundation
import NectarlinkCore
import VideoToolbox
import os

/// From the camera's pictures to the PC. Everything here runs on `queue`, where the camera
/// hands them over; only what comes out of the encoder is sent from its own thread.
final class WebcamPipeline: @unchecked Sendable {
    enum End: Equatable, Sendable {
        /// The PC doesn't take any more, or the connection is gone.
        case closed
        case failed
    }

    /// What the camera gives now: the PC is told with the first picture of it.
    struct Setting: Equatable, Sendable {
        var choice: WebcamChoice
        /// The most this camera can do.
        var largest: WebcamChoice.Size
    }

    /// What the PC was told last.
    private struct Format: Equatable {
        var codec: WebcamPacket.Codec
        var setting: Setting
        var frame: WebcamFrame
    }

    let queue = DispatchQueue(label: "app.nectarlink.webcam.pictures", qos: .userInteractive)

    private let stream: MirrorStream
    private var codec: WebcamPacket.Codec
    private var setting: Setting
    /// Told once, when it's over.
    private let over: @Sendable (End) -> Void
    /// Told once, with the first picture that's sent.
    private let began: @Sendable () -> Void

    private var encoder: WebcamEncoder?
    private var sent: Format?
    private var transfer: VTPixelTransferSession?
    private var frames: (size: WebcamChoice.Size, pool: CVPixelBufferPool)?
    private var latest = CMTime.invalid
    private var wantsWhole = true
    private var asks = KeyframeAsks()
    private var isRetrying = false
    private var restarts = 0
    private var hasBegun = false
    private var isOver = false
    /// Goes up with each encoder, so what an old one still says isn't taken for the new one's.
    private var round = 0
    private static let log = Logger(subsystem: "app.nectarlink", category: "webcam")
    /// How often the encoder for every PC may break before it's given up.
    private static let mostRestarts = 3

    init(
        stream: MirrorStream, codec: WebcamPacket.Codec, setting: Setting,
        began: @escaping @Sendable () -> Void, over: @escaping @Sendable (End) -> Void
    ) {
        self.stream = stream
        self.codec = codec
        self.setting = setting
        self.began = began
        self.over = over
    }

    // MARK: From the camera (on `queue`)

    func show(_ picture: CVPixelBuffer, at time: CMTime) {
        guard !isOver else { return }
        let width = CVPixelBufferGetWidth(picture), height = CVPixelBufferGetHeight(picture)
        let size = setting.choice.size
        let frame = WebcamFrame(size: size, sourceWidth: width, sourceHeight: height)
        guard let ready = width == size.width && height == size.height ? picture : fitted(picture, to: size) else {
            Self.log.error("a picture couldn't be made ready")
            return
        }
        do {
            try prepareEncoder()
            guard tell(Format(codec: codec, setting: setting, frame: frame)) else { return end(.closed) }
            try encoder?.encode(ready, at: time, whole: wantsWhole)
            wantsWhole = false
            letOut(time)
        } catch {
            broke(error)
        }
    }

    // MARK: From elsewhere

    /// The camera or the size changed. Pictures still on their way in the old size are scaled.
    func change(_ new: Setting) {
        queue.async { self.setting = new }
    }

    /// The PC needs a whole picture, to start or after it missed some.
    func requestWhole() {
        queue.async { self.wantWhole() }
    }

    func stop() {
        queue.sync {
            isOver = true
            round += 1
            encoder?.finish()
            encoder = nil
        }
    }

    // MARK: Inside

    /// Some encoders keep a picture until the next one comes. When the camera pauses there is none,
    /// and the PC would stay one behind.
    private func letOut(_ time: CMTime) {
        latest = time
        queue.asyncAfter(deadline: .now() + .milliseconds(100)) {
            guard !self.isOver, self.latest == time else { return }
            self.encoder?.finish()
        }
    }

    private func prepareEncoder() throws {
        let size = setting.choice.size, fps = setting.choice.fps
        if let encoder, encoder.codec == codec, encoder.size == size, encoder.fps == fps { return }
        // What the old one still has belongs to the old format, so it goes first.
        encoder?.finish()
        encoder = nil
        round += 1
        let round = round
        do {
            encoder = try make(codec, size, fps, round)
        } catch where codec == .h265 {
            Self.log.notice("no H.265 for this size: H.264 then")
            codec = .h264
            encoder = try make(codec, size, fps, round)
        }
        wantsWhole = true
    }

    private func make(_ codec: WebcamPacket.Codec, _ size: WebcamChoice.Size, _ fps: Int, _ round: Int) throws -> WebcamEncoder {
        try WebcamEncoder(codec: codec, size: size, fps: fps) { [weak self] result in
            guard let self else { return }
            switch result {
            case .success(let picture): send(picture)
            case .failure(let error): queue.async { self.broke(error, in: round) }
            }
        }
    }

    /// Tells the PC what comes next, when that's new. False when it doesn't listen any more.
    private func tell(_ format: Format) -> Bool {
        guard format != sent else { return true }
        if sent != nil {
            // After the last picture of the old format, and with a whole one of the new.
            encoder?.finish()
            wantsWhole = true
        }
        sent = format
        let frame = format.frame, choice = format.setting.choice
        let most: UInt32 = format.setting.largest == .p2160 ? 2160 : 1080
        let box = frame.isFilled ? .zero : frame.picture
        let config = webcamConfigPicture(
            codec: format.codec.rawValue, width: UInt32(frame.width), height: UInt32(frame.height), camera: choice.side.rawValue,
            fps: UInt32(choice.fps), maxHeight: most, pictureX: UInt32(box.minX), pictureY: UInt32(box.minY),
            pictureWidth: UInt32(box.width), pictureHeight: UInt32(box.height)
        )
        return stream.send(kind: .config, timeUs: 0, data: config) != .closed
    }

    /// On the encoder's thread.
    private func send(_ picture: WebcamPacket.Picture) {
        switch stream.send(kind: picture.isWhole ? .keyframe : .frame, timeUs: picture.timeUs, data: picture.data) {
        case .queued: queue.async { self.noteSent() }
        case .dropped, .needKeyframe: requestWhole()
        case .closed: queue.async { self.end(.closed) }
        }
    }

    private func noteSent() {
        guard !hasBegun, !isOver else { return }
        hasBegun = true
        began()
    }

    private func wantWhole() {
        guard !isOver, !isRetrying else { return }
        if asks.take() {
            wantsWhole = true
            return
        }
        // Too soon after the last one: once more when it's time.
        isRetrying = true
        queue.asyncAfter(deadline: .now() + .milliseconds(500)) {
            self.isRetrying = false
            self.wantWhole()
        }
    }

    private func broke(_ error: any Error, in round: Int? = nil) {
        guard !isOver, round == nil || round == self.round else { return }
        Self.log.error("a picture can't be encoded: \(String(describing: error), privacy: .public)")
        // Behind it are still pictures of the encoder that broke. Their failures are no news.
        self.round += 1
        encoder = nil
        if codec == .h265 {
            codec = .h264
        } else {
            restarts += 1
            if restarts > Self.mostRestarts { end(.failed) }
        }
    }

    private func end(_ how: End) {
        guard !isOver else { return }
        isOver = true
        over(how)
    }

    /// The picture inside a frame that lies, with dark bars where it doesn't reach.
    private func fitted(_ picture: CVPixelBuffer, to size: WebcamChoice.Size) -> CVPixelBuffer? {
        if transfer == nil {
            VTPixelTransferSessionCreate(allocator: nil, pixelTransferSessionOut: &transfer)
            if let transfer {
                VTSessionSetProperty(transfer, key: kVTPixelTransferPropertyKey_RealTime, value: kCFBooleanTrue)
                VTSessionSetProperty(transfer, key: kVTPixelTransferPropertyKey_ScalingMode, value: kVTScalingMode_Letterbox)
            }
        }
        if frames?.size != size {
            let attributes: [CFString: Any] = [
                kCVPixelBufferWidthKey: size.width, kCVPixelBufferHeightKey: size.height,
                kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](),
            ]
            var pool: CVPixelBufferPool?
            CVPixelBufferPoolCreate(nil, nil, attributes as CFDictionary, &pool)
            frames = pool.map { (size, $0) }
        }
        guard let transfer, let pool = frames?.pool else { return nil }
        var result: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &result)
        guard let result, VTPixelTransferSessionTransferImage(transfer, from: picture, to: result) == noErr else { return nil }
        return result
    }
}
