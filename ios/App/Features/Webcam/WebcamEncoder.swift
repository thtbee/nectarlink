// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import CoreVideo
import Foundation
import VideoToolbox
import os

/// Apple's encoder, set up for a webcam: at once, in order, at a steady rate. Used from one
/// queue; pictures come out on the encoder's own thread.
final class WebcamEncoder {
    enum Failure: Error { case noEncoder(OSStatus), refused(OSStatus) }

    let codec: WebcamPacket.Codec
    let size: WebcamChoice.Size
    let fps: Int
    private let session: VTCompressionSession
    private let output: @Sendable (Result<WebcamPacket.Picture, Failure>) -> Void
    private static let log = Logger(subsystem: "app.nectarlink", category: "webcam")

    init(
        codec: WebcamPacket.Codec, size: WebcamChoice.Size, fps: Int, output: @escaping @Sendable (Result<WebcamPacket.Picture, Failure>) -> Void
    ) throws {
        self.codec = codec
        self.size = size
        self.fps = fps
        self.output = output
        var made: VTCompressionSession?
        let status = VTCompressionSessionCreate(
            allocator: nil, width: Int32(size.width), height: Int32(size.height),
            codecType: codec == .h264 ? kCMVideoCodecType_H264 : kCMVideoCodecType_HEVC,
            encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil,
            outputCallback: nil, refcon: nil, compressionSessionOut: &made
        )
        guard status == noErr, let made else { throw Failure.noEncoder(status) }
        session = made
        let rate = WebcamChoice.bitrate(size)
        let properties: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_ProfileLevel: codec == .h264 ? kVTProfileLevel_H264_High_AutoLevel : kVTProfileLevel_HEVC_Main_AutoLevel,
            // A picture that waits for a later one would add its time to the delay.
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_MaxFrameDelayCount: 1,
            kVTCompressionPropertyKey_ExpectedFrameRate: fps,
            kVTCompressionPropertyKey_AverageBitRate: rate,
            // Never more than one and a half times that in any second: bytes, then seconds.
            kVTCompressionPropertyKey_DataRateLimits: [rate / 8 * 3 / 2, 1],
            // An app that opens the webcam in the middle gets a whole picture soon.
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: 2,
            kVTCompressionPropertyKey_ColorPrimaries: kCVImageBufferColorPrimaries_ITU_R_709_2,
            kVTCompressionPropertyKey_TransferFunction: kCVImageBufferTransferFunction_ITU_R_709_2,
            kVTCompressionPropertyKey_YCbCrMatrix: kCVImageBufferYCbCrMatrix_ITU_R_709_2,
        ]
        for (key, value) in properties where VTSessionSetProperty(session, key: key, value: value as CFTypeRef) != noErr {
            // It still works; the simulator's encoder doesn't know all of them.
            Self.log.notice("this encoder doesn't know \(key as String, privacy: .public)")
        }
        VTCompressionSessionPrepareToEncodeFrames(session)
    }

    deinit {
        VTCompressionSessionInvalidate(session)
    }

    func encode(_ picture: CVPixelBuffer, at time: CMTime, whole: Bool) throws {
        let options = whole ? [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary : nil
        let output = output, codec = codec
        let status = VTCompressionSessionEncodeFrame(
            session, imageBuffer: picture, presentationTimeStamp: time, duration: .invalid, frameProperties: options, infoFlagsOut: nil
        ) { @Sendable status, _, sample in
            guard status == noErr else { return output(.failure(.refused(status))) }
            // Without one, the encoder left this picture out to keep its rate.
            guard let sample, let picture = WebcamPacket.picture(sample, codec) else { return }
            output(.success(picture))
        }
        guard status == noErr else { throw Failure.refused(status) }
    }

    /// Lets what's still inside come out, before a new format begins.
    func finish() {
        VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid)
    }
}
