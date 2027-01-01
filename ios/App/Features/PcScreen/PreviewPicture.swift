// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import AVFoundation
import CoreMedia
import Foundation
import NectarlinkCore
import Synchronization
import UIKit
import VideoToolbox

/// A made-up PC screen, as H.264 like a real PC's: what comes out is decoded and shown the same
/// way as with a PC.
enum PreviewPicture {
    static let displays = [
        PcDisplay(id: 1, width: 1920, height: 1080, primary: true, preview: small(1), number: 1, name: nil),
        PcDisplay(id: 2, width: 1440, height: 900, primary: false, preview: small(2), number: 2, name: nil),
    ]
    static let windows = [
        PcWindow(id: "w1", title: "Holiday plans", preview: small(3)), PcWindow(id: "w2", title: "Budget 2027", preview: small(4)),
    ]

    /// What a PC sends after it was asked for `display`.
    static func events(pc: String, display: UInt32?, isWindow: Bool) -> [Event] {
        let size = display == 2 ? CGSize(width: 1440, height: 896) : isWindow ? CGSize(width: 960, height: 720) : CGSize(width: 1280, height: 720)
        guard let data = encoded(size, seed: Int(display ?? 1)) else { return [.pcMirrorCaptureFailed(id: pc)] }
        return [
            .pcMirrorConfig(id: pc, codec: "h264", width: UInt32(size.width), height: UInt32(size.height), display: isWindow ? nil : display ?? 1),
            .pcMirrorFrame(id: pc, keyframe: true, timeUs: 0, data: data),
        ]
    }

    private static func small(_ seed: Int) -> Data {
        UIGraphicsImageRenderer(size: CGSize(width: 160, height: 100)).pngData { draw(in: $0.cgContext, CGSize(width: 160, height: 100), seed) }
    }

    /// A desktop with two windows and a bar.
    private static func draw(in context: CGContext, _ size: CGSize, _ seed: Int) {
        let (width, height) = (size.width, size.height)
        context.setFillColor(UIColor(hue: 0.55 + Double(seed) * 0.08, saturation: 0.45, brightness: 0.55, alpha: 1).cgColor)
        context.fill(CGRect(origin: .zero, size: size))
        for (x, y, w, h) in [(0.08, 0.1, 0.5, 0.6), (0.46, 0.28, 0.46, 0.52)] {
            let window = CGRect(x: x * width, y: y * height, width: w * width, height: h * height)
            context.setFillColor(UIColor(white: 0.97, alpha: 1).cgColor)
            context.fill(window)
            context.setFillColor(UIColor(white: 0.85, alpha: 1).cgColor)
            context.fill(CGRect(x: window.minX, y: window.minY, width: window.width, height: 0.05 * height))
            context.setFillColor(UIColor(white: 0.7, alpha: 1).cgColor)
            for line in 0..<6 {
                context.fill(CGRect(
                    x: window.minX + 0.03 * width, y: window.minY + (0.09 + Double(line) * 0.055) * height,
                    width: window.width * (line % 3 == 2 ? 0.45 : 0.8), height: 0.018 * height
                ))
            }
        }
        context.setFillColor(UIColor(white: 0.12, alpha: 1).cgColor)
        context.fill(CGRect(x: 0, y: 0.93 * height, width: width, height: 0.07 * height))
    }

    /// A second of video in a file, as one that lies on a PC.
    static func movie(_ size: CGSize) async throws -> Data {
        let file = URL.temporaryDirectory.appending(path: "preview-\(UUID().uuidString).mp4")
        defer { try? FileManager.default.removeItem(at: file) }
        let writer = try AVAssetWriter(outputURL: file, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: size.width, AVVideoHeightKey: size.height,
        ])
        let pictures = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: nil)
        writer.add(input)
        writer.startWriting()
        writer.startSession(atSourceTime: .zero)
        for frame in 0..<10 {
            while !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(10)) }
            if let picture = pixels(size, frame) { pictures.append(picture, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: 10)) }
        }
        input.markAsFinished()
        await writer.finishWriting()
        return try Data(contentsOf: file)
    }

    // MARK: H.264

    /// One whole picture with its parameters, units divided by start codes.
    static func encoded(_ size: CGSize, seed: Int) -> Data? {
        guard let picture = pixels(size, seed) else { return nil }
        var made: VTCompressionSession?
        guard VTCompressionSessionCreate(
            allocator: nil, width: Int32(size.width), height: Int32(size.height), codecType: kCMVideoCodecType_H264, encoderSpecification: nil,
            imageBufferAttributes: nil, compressedDataAllocator: nil, outputCallback: nil, refcon: nil, compressionSessionOut: &made
        ) == noErr, let session = made else { return nil }
        defer { VTCompressionSessionInvalidate(session) }
        VTSessionSetProperty(session, key: kVTCompressionPropertyKey_AllowFrameReordering, value: kCFBooleanFalse)
        let result = Mutex<Data?>(nil)
        VTCompressionSessionEncodeFrame(
            session, imageBuffer: picture, presentationTimeStamp: .zero, duration: .invalid,
            frameProperties: [kVTEncodeFrameOptionKey_ForceKeyFrame: true] as CFDictionary, infoFlagsOut: nil
        ) { status, _, sample in
            guard status == noErr, let sample, let data = annexB(sample) else { return }
            result.withLock { $0 = data }
        }
        VTCompressionSessionCompleteFrames(session, untilPresentationTimeStamp: .invalid)
        return result.withLock { $0 }
    }

    private static func pixels(_ size: CGSize, _ seed: Int) -> CVPixelBuffer? {
        var buffer: CVPixelBuffer?
        CVPixelBufferCreate(
            nil, Int(size.width), Int(size.height), kCVPixelFormatType_32BGRA, [kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary] as CFDictionary, &buffer
        )
        guard let buffer else { return nil }
        CVPixelBufferLockBaseAddress(buffer, [])
        defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
        guard let context = CGContext(
            data: CVPixelBufferGetBaseAddress(buffer), width: Int(size.width), height: Int(size.height), bitsPerComponent: 8,
            bytesPerRow: CVPixelBufferGetBytesPerRow(buffer), space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else { return nil }
        context.translateBy(x: 0, y: size.height)
        context.scaleBy(x: 1, y: -1)
        draw(in: context, size, seed)
        return buffer
    }

    private static func annexB(_ sample: CMSampleBuffer) -> Data? {
        guard let format = CMSampleBufferGetFormatDescription(sample), let block = CMSampleBufferGetDataBuffer(sample) else { return nil }
        let code = Data([0, 0, 0, 1])
        var out = Data()
        for index in 0..<2 {
            var pointer: UnsafePointer<UInt8>?
            var size = 0
            guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                format, parameterSetIndex: index, parameterSetPointerOut: &pointer, parameterSetSizeOut: &size, parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil
            ) == noErr, let pointer else { return nil }
            out += code + Data(bytes: pointer, count: size)
        }
        var bytes = [UInt8](repeating: 0, count: CMBlockBufferGetDataLength(block))
        guard CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: bytes.count, destination: &bytes) == noErr else { return nil }
        var place = 0
        while place + 4 <= bytes.count {
            let length = bytes[place..<place + 4].reduce(0) { $0 << 8 | Int($1) }
            guard length > 0, place + 4 + length <= bytes.count else { break }
            out += code + Data(bytes[place + 4..<place + 4 + length])
            place += 4 + length
        }
        return out
    }
}
#endif
