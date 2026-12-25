// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import CoreVideo
import Foundation
import VideoToolbox
import os

/// Apple's H.264 encoder, set up for a screen that somebody watches while it's used: pictures
/// come out at once and in order, and a whole one only when it's asked for.
///
/// Used from one queue. Pictures come out on the encoder's own thread.
final class VideoEncoder {
    enum Failure: Error { case noEncoder(OSStatus), refused(OSStatus) }

    let size: MirrorShape.Size
    private let session: VTCompressionSession
    private let output: @Sendable (H264.Picture) -> Void
    private static let log = Logger(subsystem: "app.nectarlink", category: "mirror")

    init(size: MirrorShape.Size, fps: Int, bitrate: Int, output: @escaping @Sendable (H264.Picture) -> Void) throws {
        self.size = size
        self.output = output
        var made: VTCompressionSession?
        let status = VTCompressionSessionCreate(
            allocator: nil, width: Int32(size.width), height: Int32(size.height), codecType: kCMVideoCodecType_H264,
            encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil,
            outputCallback: nil, refcon: nil, compressionSessionOut: &made
        )
        guard status == noErr, let made else { throw Failure.noEncoder(status) }
        session = made
        let rate = max(500_000, bitrate)
        let properties: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_High_AutoLevel,
            // A picture that waits for a later one would add its time to the delay.
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_MaxFrameDelayCount: 1,
            kVTCompressionPropertyKey_ExpectedFrameRate: max(1, fps),
            kVTCompressionPropertyKey_AverageBitRate: rate,
            // Never more than one and a half times that in any second: bytes, then seconds.
            kVTCompressionPropertyKey_DataRateLimits: [rate / 8 * 3 / 2, 1],
            // Whole pictures come when the PC asks. This is for one that never does.
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: 10,
            kVTCompressionPropertyKey_ColorPrimaries: kCVImageBufferColorPrimaries_ITU_R_709_2,
            kVTCompressionPropertyKey_TransferFunction: kCVImageBufferTransferFunction_ITU_R_709_2,
            kVTCompressionPropertyKey_YCbCrMatrix: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
        ]
        for (key, value) in properties {
            // An encoder that doesn't know one of them still works; the simulator's doesn't know all.
            if VTSessionSetProperty(session, key: key, value: value as CFTypeRef) != noErr {
                Self.log.notice("this encoder doesn't know \(key as String, privacy: .public)")
            }
        }
        VTCompressionSessionPrepareToEncodeFrames(session)
    }

    deinit {
        VTCompressionSessionInvalidate(session)
    }

    func encode(_ picture: CVPixelBuffer, at time: CMTime, whole: Bool) throws {
        let options = whole ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        let output = output
        let status = VTCompressionSessionEncodeFrame(
            session, imageBuffer: picture, presentationTimeStamp: time, duration: .invalid, frameProperties: options, infoFlagsOut: nil
        ) { @Sendable status, _, sample in
            guard status == noErr, let sample, let picture = H264.picture(sample) else { return }
            output(picture)
        }
        guard status == noErr else { throw Failure.refused(status) }
    }

    /// Lets what's still inside come out.
    func finish() {
        VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid)
    }
}
