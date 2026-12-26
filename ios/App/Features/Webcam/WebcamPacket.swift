// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import Foundation

/// Encoded pictures as a PC takes them from a webcam (docs/protocol/webcam.md §3): Annex B,
/// each beginning with the mark that says so, and the parameter sets before a whole one.
enum WebcamPacket {
    enum Codec: String, Sendable { case h264, h265 }

    static func mark(_ codec: Codec) -> Data {
        switch codec {
        case .h264: Data([0, 0, 0, 1, 9, 0xf0])
        case .h265: Data([0, 0, 0, 1, 0x46, 1, 0x50])
        }
    }

    /// What kind of part starts with this byte.
    static func kind(_ byte: UInt8, _ codec: Codec) -> UInt8 {
        codec == .h264 ? byte & 0x1f : byte >> 1 & 0x3f
    }

    /// `body` is what the encoder made, with lengths where the start codes go. An encoder that
    /// writes the mark itself doesn't get a second one.
    static func picture(_ body: Data, lengthBytes: Int, sets: Data?, _ codec: Codec) -> Data? {
        var body = body[...]
        let markKind: UInt8 = codec == .h264 ? 9 : 35
        if let length = firstLength(body, lengthBytes), body.count > lengthBytes + length,
           kind(body[body.startIndex + lengthBytes], codec) == markKind {
            body = body.dropFirst(lengthBytes + length)
        }
        guard let parts = H264.annexB(Data(body), lengthBytes: lengthBytes) else { return nil }
        return mark(codec) + (sets ?? Data()) + parts
    }

    private static func firstLength(_ data: Data, _ lengthBytes: Int) -> Int? {
        guard (1...4).contains(lengthBytes), data.count > lengthBytes else { return nil }
        let length = data.prefix(lengthBytes).reduce(0) { $0 << 8 | Int($1) }
        return length > 0 && length <= data.count - lengthBytes ? length : nil
    }

    struct Picture: Sendable {
        var data: Data
        var isWhole: Bool
        var timeUs: UInt64
    }

    /// One picture out of Apple's encoder. Nil when there's nothing to send in it.
    static func picture(_ sample: CMSampleBuffer, _ codec: Codec) -> Picture? {
        guard
            CMSampleBufferDataIsReady(sample), let format = CMSampleBufferGetFormatDescription(sample),
            let block = CMSampleBufferGetDataBuffer(sample),
            let parameters = codec == .h264 ? H264.parameters(of: format) : hevcParameters(of: format)
        else { return nil }
        let length = CMBlockBufferGetDataLength(block)
        guard length > 0 else { return nil }
        var raw = Data(count: length)
        let copied = raw.withUnsafeMutableBytes { bytes in
            bytes.baseAddress.map { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0) } ?? -1
        }
        let isWhole = isWhole(sample)
        guard copied == noErr, let data = picture(raw, lengthBytes: parameters.lengthBytes, sets: isWhole ? parameters.sets : nil, codec) else { return nil }
        return Picture(data: data, isWhole: isWhole, timeUs: H264.microseconds(CMSampleBufferGetPresentationTimeStamp(sample)))
    }

    private static func isWhole(_ sample: CMSampleBuffer) -> Bool {
        guard
            let list = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]],
            let first = list.first
        else { return true }
        return first[kCMSampleAttachmentKey_NotSync] as? Bool != true
    }

    private static func hevcParameters(of format: CMFormatDescription) -> (sets: Data, lengthBytes: Int)? {
        var count = 0
        var lengthBytes: Int32 = 0
        guard CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
            format, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil,
            parameterSetCountOut: &count, nalUnitHeaderLengthOut: &lengthBytes
        ) == noErr, count >= 3 else { return nil }
        var sets = Data()
        for index in 0..<count {
            var bytes: UnsafePointer<UInt8>?
            var size = 0
            guard CMVideoFormatDescriptionGetHEVCParameterSetAtIndex(
                format, parameterSetIndex: index, parameterSetPointerOut: &bytes, parameterSetSizeOut: &size,
                parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil
            ) == noErr, let bytes, size > 0 else { return nil }
            sets += H264.startCode
            sets += Data(bytes: bytes, count: size)
        }
        return (sets, Int(lengthBytes))
    }
}
