// SPDX-License-Identifier: GPL-3.0-or-later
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
    private let fps: Int
    private let bitrate: Int
    /// Told once, when the PC doesn't take any more or a picture can't be encoded.
    private let over: @Sendable (MirrorEndReason) -> Void

    private var encoder: VideoEncoder?
    private var rotation: VTPixelRotationSession?
    private var turnedPictures: CVPixelBufferPool?
    /// The last picture, for a whole one while nothing moves on the screen: iOS then sends none.
    private var latest: CVPixelBuffer?
    private var latestTime = CMTime.zero
    private var wantsWhole = true
    private var asks = KeyframeAsks()
    private var isRetrying = false
    private var isOver = false
    private var soundFormat: (rate: UInt32, channels: UInt8)?
    private static let log = Logger(subsystem: "app.nectarlink", category: "mirror")

    init(video: MirrorStream, sound: MirrorStream?, fps: Int, bitrate: Int, over: @escaping @Sendable (MirrorEndReason) -> Void) {
        self.video = video
        self.sound = sound
        self.fps = fps
        self.bitrate = bitrate
        self.over = over
    }

    // MARK: From the screen (on `queue`)

    func show(_ picture: CVPixelBuffer, at time: CMTime, orientation: CGImagePropertyOrientation = .up) {
        guard !isOver else { return }
        let turn = MirrorShape.turn(for: orientation)
        guard let upright = turn == 0 ? picture : turned(picture, by: turn) else { return }
        latest = upright
        latestTime = time
        encode(upright, at: time)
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
        } catch {
            Self.log.error("the screen can't be encoded: \(String(describing: error), privacy: .public)")
            end(.captureFailed)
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
            let attributes: [CFString: Any] = [
                kCVPixelBufferWidthKey: size.0, kCVPixelBufferHeightKey: size.1,
                kCVPixelBufferPixelFormatTypeKey: CVPixelBufferGetPixelFormatType(picture),
                kCVPixelBufferIOSurfacePropertiesKey: [CFString: Any](),
            ]
            turnedPictures = nil
            CVPixelBufferPoolCreate(nil, nil, attributes as CFDictionary, &turnedPictures)
        }
        guard let turnedPictures else { return nil }
        var result: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, turnedPictures, &result)
        guard let result, VTPixelRotationSessionRotateImage(rotation, picture, result) == noErr else { return nil }
        return result
    }

    private func poolSize(_ pool: CVPixelBufferPool) -> (Int, Int) {
        let attributes = CVPixelBufferPoolGetPixelBufferAttributes(pool) as? [CFString: Any]
        return (attributes?[kCVPixelBufferWidthKey] as? Int ?? 0, attributes?[kCVPixelBufferHeightKey] as? Int ?? 0)
    }
}
