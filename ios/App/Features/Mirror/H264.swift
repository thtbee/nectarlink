// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import CoreMedia
import Foundation

/// H.264 as a PC takes it (docs/protocol/mirror.md §3): Annex B, with a start code before each
/// part, and the parameter sets before each whole picture. Apple's encoder writes the length
/// of each part instead, and keeps the parameter sets apart.
enum H264 {
    static let startCode = Data([0, 0, 0, 1])

    /// Puts start codes where the lengths are. Nil when a length doesn't fit: then something
    /// is broken, and sending it would only show garbage.
    static func annexB(_ data: Data, lengthBytes: Int = 4) -> Data? {
        guard (1...4).contains(lengthBytes) else { return nil }
        var result = Data(capacity: data.count + 16)
        var at = data.startIndex
        while at < data.endIndex {
            guard data.distance(from: at, to: data.endIndex) >= lengthBytes else { return nil }
            var length = 0
            for _ in 0..<lengthBytes {
                length = length << 8 | Int(data[at])
                at += 1
            }
            guard length > 0, length <= data.distance(from: at, to: data.endIndex) else { return nil }
            result += startCode
            result += data[at..<(at + length)]
            at += length
        }
        return result.isEmpty ? nil : result
    }

    /// The parameter sets of a picture's format, each with its start code, and how many bytes
    /// its lengths take.
    static func parameters(of format: CMFormatDescription) -> (sets: Data, lengthBytes: Int)? {
        var count = 0
        var lengthBytes: Int32 = 0
        guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
            format, parameterSetIndex: 0, parameterSetPointerOut: nil, parameterSetSizeOut: nil,
            parameterSetCountOut: &count, nalUnitHeaderLengthOut: &lengthBytes
        ) == noErr, count >= 2 else { return nil }
        var sets = Data()
        for index in 0..<count {
            var bytes: UnsafePointer<UInt8>?
            var size = 0
            guard CMVideoFormatDescriptionGetH264ParameterSetAtIndex(
                format, parameterSetIndex: index, parameterSetPointerOut: &bytes, parameterSetSizeOut: &size,
                parameterSetCountOut: nil, nalUnitHeaderLengthOut: nil
            ) == noErr, let bytes, size > 0 else { return nil }
            sets += startCode
            sets += Data(bytes: bytes, count: size)
        }
        return (sets, Int(lengthBytes))
    }

    struct Picture: Sendable {
        var data: Data
        /// It starts fresh: nothing before it is needed to show it.
        var isWhole: Bool
        var timeUs: UInt64
    }

    /// One encoded picture out of Apple's encoder. Nil when there's nothing to send in it.
    static func picture(_ sample: CMSampleBuffer) -> Picture? {
        guard
            CMSampleBufferDataIsReady(sample), let format = CMSampleBufferGetFormatDescription(sample),
            let block = CMSampleBufferGetDataBuffer(sample), let parameters = parameters(of: format)
        else { return nil }
        let length = CMBlockBufferGetDataLength(block)
        guard length > 0 else { return nil }
        var raw = Data(count: length)
        let copied = raw.withUnsafeMutableBytes { bytes in
            bytes.baseAddress.map { CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: length, destination: $0) } ?? -1
        }
        guard copied == noErr, let body = annexB(raw, lengthBytes: parameters.lengthBytes) else { return nil }
        let isWhole = isWhole(sample)
        return Picture(data: isWhole ? parameters.sets + body : body, isWhole: isWhole, timeUs: microseconds(CMSampleBufferGetPresentationTimeStamp(sample)))
    }

    private static func isWhole(_ sample: CMSampleBuffer) -> Bool {
        guard
            let list = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[CFString: Any]],
            let first = list.first
        else { return true }
        return first[kCMSampleAttachmentKey_NotSync] as? Bool != true
    }

    static func microseconds(_ time: CMTime) -> UInt64 {
        guard time.isNumeric else { return 0 }
        return UInt64(max(0, time.seconds * 1_000_000))
    }

    /// The kinds of the parts in Annex B data, in their order: 7 and 8 are parameter sets, 5 is
    /// a whole picture, 1 one that needs others.
    static func kinds(in data: Data) -> [UInt8] {
        let bytes = [UInt8](data)
        var kinds: [UInt8] = []
        var at = 0
        while at + 4 < bytes.count {
            if bytes[at] == 0, bytes[at + 1] == 0, bytes[at + 2] == 0, bytes[at + 3] == 1 {
                kinds.append(bytes[at + 4] & 0x1f)
                at += 5
            } else {
                at += 1
            }
        }
        return kinds
    }
}
