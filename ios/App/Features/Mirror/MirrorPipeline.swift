// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import CoreVideo
import Foundation
import ImageIO
import NectarlinkCore
import VideoToolbox
import os

/// From captured pictures and sound to the PC. Everything here runs on `queue`, where iOS
/// hands over what it captured: only the encoder's results come on a thread of its own, and
/// the core's stream takes them from any.
final class MirrorPipeline: @unchecked Sendable {
    let queue = DispatchQueue(label: "app.nectarlink.mirror", qos: .userInteractive)

    private let video: MirrorStream
    private let sound: MirrorStream?
    private let maxSize: Int
    private let fps: Int
    private let bitrate: Int
    /// Told once, when the PC doesn't take any more or a picture can't be encoded.
    private let over: @Sendable (MirrorEndReason) -> Void

    private var encoder: VideoEncoder?
    private var rotation: VTPixelRotationSession?
    private var turnedPictures: CVPixelBufferPool?
    private var transfer: VTPixelTransferSession?
    private var fittedPictures: CVPixelBufferPool?
    /// One that came sooner than the PC wants them. It goes when it's time, or the last movement
    /// before the screen stands still would never be seen.
    private var early: Captured?
    private var lastShown: CMTime?
    /// The last picture, for a whole one while nothing moves on the screen: iOS then sends none.
    private var latest: CVPixelBuffer?
    private var latestTime = CMTime.zero
    private var wantsWhole = true
    private var asks = KeyframeAsks()
    private var isRetrying = false
    private var isOver = false
    private var soundFormat: (rate: UInt32, channels: UInt8)?
    private static let log = Logger(subsystem: "app.nectarlink", category: "mirror")

    private struct Captured {
        var picture: CVPixelBuffer
        var time: CMTime
        var orientation: CGImagePropertyOrientation
        var content: CGRect?
    }

    init(
        video: MirrorStream, sound: MirrorStream?, maxSize: Int, fps: Int, bitrate: Int, over: @escaping @Sendable (MirrorEndReason) -> Void
    ) {
        self.video = video
        self.sound = sound
        self.maxSize = maxSize
        self.fps = max(1, fps)
        self.bitrate = bitrate
        self.over = over
    }

    // MARK: From the screen (on `queue`)

    /// A picture as iOS captured it, in any size and format. `content` is the part to show, in
    /// pixels, when it isn't all of it.
    func show(_ picture: CVPixelBuffer, at time: CMTime, orientation: CGImagePropertyOrientation = .up, content: CGRect? = nil) {
        guard !isOver else { return }
        let captured = Captured(picture: picture, time: time, orientation: orientation, content: content)
        if let lastShown {
            let since = CMTimeSubtract(time, lastShown).seconds, interval = 1 / Double(fps)
            // A little early is on time: a screen's pictures don't come to the millisecond.
            if since >= 0, since < interval - 0.004 {
                let isWaiting = early != nil
                early = captured
                if !isWaiting { queue.asyncAfter(deadline: .now() + (interval - since)) { self.showEarly() } }
                return
            }
        }
        early = nil
        take(captured)
    }

    private func showEarly() {
        guard let captured = early else { return }
        early = nil
        take(captured)
    }

    private func take(_ captured: Captured) {
        guard !isOver else { return }
        lastShown = captured.time
        guard let picture = prepared(captured.picture, orientation: captured.orientation, content: captured.content) else {
            Self.log.error("a picture couldn't be made ready")
            return
        }
        latest = picture
        // A whole picture sent in between may have a later time already.
        let next = CMTimeAdd(latestTime, CMTime(value: 1, timescale: 1000))
        latestTime = encoder == nil ? captured.time : max(captured.time, next)
        encode(picture, at: latestTime)
    }

    func play(_ sample: CMSampleBuffer) {
        guard !isOver, let sound, let captured = SoundPackets.sound(sample) else { return }
        if soundFormat?.rate != captured.rate || soundFormat?.channels != captured.channels {
            soundFormat = (captured.rate, captured.channels)
            _ = sound.send(kind: .config, timeUs: 0, data: mirrorAudioConfig(rate: captured.rate, channels: captured.channels))
        }
        let step = UInt64(SoundPackets.frames) * 1_000_000 / UInt64(captured.rate)
        for (index, packet) in captured.packets.enumerated() {
            // Sound that doesn't fit is left out. It never ends the picture.
            if sound.send(kind: .frame, timeUs: captured.timeUs + UInt64(index) * step, data: packet) == .closed { return }
        }
    }

    // MARK: From the PC (any thread)

    /// The PC needs a whole picture, to start or after it missed some.
    func requestWhole() {
        queue.async { self.wantWhole() }
    }

    func stop() {
        queue.sync {
            isOver = true
            encoder?.finish()
            encoder = nil
            latest = nil
            early = nil
        }
    }

    // MARK: Inside

    private func encode(_ picture: CVPixelBuffer, at time: CMTime) {
        let size = MirrorShape.Size(width: CVPixelBufferGetWidth(picture), height: CVPixelBufferGetHeight(picture))
        do {
            if encoder?.size != size {
                // What the old one still has goes first: its pictures belong to the old format.
                encoder?.finish()
                encoder = try VideoEncoder(size: size, fps: fps, bitrate: bitrate) { [weak self] in self?.send($0) }
                let format = mirrorConfig(width: UInt32(size.width), height: UInt32(size.height), session: 0)
                if video.send(kind: .config, timeUs: 0, data: format) == .closed { return end(.stoppedByViewer) }
                wantsWhole = true
            }
            try encoder?.encode(picture, at: time, whole: wantsWhole)
            wantsWhole = false
            letOut(time)
        } catch {
            Self.log.error("the screen can't be encoded: \(String(describing: error), privacy: .public)")
            end(.captureFailed)
        }
    }

    /// Some encoders keep a picture until the next one comes. On a screen that stands still there
    /// is none, and the PC would never see the last change.
    private func letOut(_ time: CMTime) {
        queue.asyncAfter(deadline: .now() + .milliseconds(60)) {
            guard !self.isOver, self.latestTime == time else { return }
            self.encoder?.finish()
        }
    }

    /// On the encoder's thread.
    private func send(_ picture: H264.Picture) {
        switch video.send(kind: picture.isWhole ? .keyframe : .frame, timeUs: picture.timeUs, data: picture.data) {
        case .queued: break
        case .dropped, .needKeyframe: requestWhole()
        case .closed: queue.async { self.end(.stoppedByViewer) }
        }
    }

    private func wantWhole() {
        guard !isOver, !isRetrying else { return }
        guard asks.take() else {
            // Too soon after the last one: once more when it's time, or the PC would wait for
            // the next movement on the screen.
            isRetrying = true
            queue.asyncAfter(deadline: .now() + .milliseconds(500)) {
                self.isRetrying = false
                self.wantWhole()
            }
            return
        }
        wantsWhole = true
        guard let latest else { return }
        // The time has to move on, or the encoder refuses the same picture again.
        let now = CMClockGetTime(CMClockGetHostTimeClock())
        latestTime = max(now, CMTimeAdd(latestTime, CMTime(value: 1, timescale: 1000)))
        encode(latest, at: latestTime)
    }

    private func end(_ reason: MirrorEndReason) {
        guard !isOver else { return }
        isOver = true
        over(reason)
    }

    /// The picture the PC gets: only what's shown, no larger than it asked for, upright, and in
    /// the format of the protocol. Always one of our own, because iOS lends only a few.
    func prepared(_ picture: CVPixelBuffer, orientation: CGImagePropertyOrientation, content: CGRect?) -> CVPixelBuffer? {
        let whole = CGRect(x: 0, y: 0, width: CVPixelBufferGetWidth(picture), height: CVPixelBufferGetHeight(picture))
        let shown = content ?? whole
        let size = MirrorShape.fit(MirrorShape.Size(width: Int(shown.width.rounded()), height: Int(shown.height.rounded())), limit: maxSize)
        guard let fitted = fitted(picture, showing: shown, of: whole, to: size) else { return nil }
        let turn = MirrorShape.turn(for: orientation)
        return turn == 0 ? fitted : turned(fitted, by: turn)
    }

    private func fitted(_ picture: CVPixelBuffer, showing shown: CGRect, of whole: CGRect, to size: MirrorShape.Size) -> CVPixelBuffer? {
        if transfer == nil {
            VTPixelTransferSessionCreate(allocator: nil, pixelTransferSessionOut: &transfer)
            guard let transfer else { return nil }
            let properties: [CFString: Any] = [
                kVTPixelTransferPropertyKey_RealTime: true,
                // The shape stays. What the encoder's blocks leave over is a thin dark edge.
                kVTPixelTransferPropertyKey_ScalingMode: kVTScalingMode_Letterbox,
                kVTPixelTransferPropertyKey_DestinationColorPrimaries: kCVImageBufferColorPrimaries_ITU_R_709_2,
                kVTPixelTransferPropertyKey_DestinationTransferFunction: kCVImageBufferTransferFunction_ITU_R_709_2,
                kVTPixelTransferPropertyKey_DestinationYCbCrMatrix: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
            ]
            for (key, value) in properties { VTSessionSetProperty(transfer, key: key, value: value as CFTypeRef) }
        }
        if fittedPictures.map({ poolSize($0) != (size.width, size.height) }) ?? true {
            fittedPictures = Self.pool(size.width, size.height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange)
        }
        guard let transfer, let fittedPictures else { return nil }
        // The part to take, as Apple's scaler reads it: how far its middle is from the picture's.
        let aperture: [CFString: Any] = [
            kCVImageBufferCleanApertureWidthKey: Double(shown.width),
            kCVImageBufferCleanApertureHeightKey: Double(shown.height),
            kCVImageBufferCleanApertureHorizontalOffsetKey: Double(shown.midX - whole.midX),
            kCVImageBufferCleanApertureVerticalOffsetKey: Double(shown.midY - whole.midY),
        ]
        CVBufferSetAttachment(picture, kCVImageBufferCleanApertureKey, aperture as CFDictionary, .shouldNotPropagate)
        var result: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, fittedPictures, &result)
        guard let result else { return nil }
        let status = VTPixelTransferSessionTransferImage(transfer, from: picture, to: result)
        guard status == noErr else {
            Self.log.error("a picture couldn't be scaled: \(status, privacy: .public)")
            return nil
        }
        return result
    }

    private func turned(_ picture: CVPixelBuffer, by degrees: Int) -> CVPixelBuffer? {
        let width = CVPixelBufferGetWidth(picture), height = CVPixelBufferGetHeight(picture)
        let size = degrees == 180 ? (width, height) : (height, width)
        if rotation == nil { VTPixelRotationSessionCreate(nil, &rotation) }
        guard let rotation else { return nil }
        let angle = switch degrees {
        case 90: kVTRotation_CW90
        case 180: kVTRotation_180
        default: kVTRotation_CCW90
        }
        VTSessionSetProperty(rotation, key: kVTPixelRotationPropertyKey_Rotation, value: angle)
        if turnedPictures.map({ poolSize($0) != size }) ?? true {
            turnedPictures = Self.pool(size.0, size.1, CVPixelBufferGetPixelFormatType(picture))
        }
        guard let turnedPictures else { return nil }
        var result: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, turnedPictures, &result)
        guard let result, VTPixelRotationSessionRotateImage(rotation, picture, result) == noErr else { return nil }
        return result
    }

    private static func pool(_ width: Int, _ height: Int, _ format: OSType) -> CVPixelBufferPool? {
        let attributes: [CFString: Any] = [
            kCVPixelBufferWidthKey: width, kCVPixelBufferHeightKey: height, kCVPixelBufferPixelFormatTypeKey: format,
            kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](),
        ]
        var pool: CVPixelBufferPool?
        CVPixelBufferPoolCreate(nil, nil, attributes as CFDictionary, &pool)
        return pool
    }

    private func poolSize(_ pool: CVPixelBufferPool) -> (Int, Int) {
        let attributes = CVPixelBufferPoolGetPixelBufferAttributes(pool) as? [CFString: Any]
        return (attributes?[kCVPixelBufferWidthKey] as? Int ?? 0, attributes?[kCVPixelBufferHeightKey] as? Int ?? 0)
    }
}
