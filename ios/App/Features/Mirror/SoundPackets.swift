// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFAudio
import CoreMedia
import Foundation

/// The iPhone's sound as a PC takes it (docs/protocol/mirror.md §5): 16-bit samples, left and
/// right in turn, a few milliseconds in each packet.
enum SoundPackets {
    /// 10 ms at 48 kHz, as Android sends.
    static let frames = 480

    /// `samples`, one list per channel, as 16-bit little-endian in turn. Louder than full is
    /// cut off, not wrapped around.
    static func interleaved(_ channels: [[Float]]) -> Data {
        guard let count = channels.map(\.count).min(), count > 0 else { return Data() }
        var data = Data(capacity: count * channels.count * 2)
        for index in 0..<count {
            for channel in channels {
                let value = channel[index]
                let sample = Int16((max(-1, min(1, value.isFinite ? value : 0)) * Float(Int16.max)).rounded())
                withUnsafeBytes(of: sample.littleEndian) { data.append(contentsOf: $0) }
            }
        }
        return data
    }

    struct Sound: Equatable, Sendable {
        var rate: UInt32
        var channels: UInt8
        /// One after the other, each of `frames` samples or fewer.
        var packets: [Data]
        var timeUs: UInt64
    }

    /// What iOS captured, cut into packets. Nil when it isn't sound a PC can play.
    static func sound(_ sample: CMSampleBuffer) -> Sound? {
        guard
            let format = CMSampleBufferGetFormatDescription(sample),
            let description = CMAudioFormatDescriptionGetStreamBasicDescription(format)?.pointee,
            let layout = AVAudioFormat(streamDescription: [description]),
            layout.commonFormat == .pcmFormatFloat32, (8000...96000).contains(description.mSampleRate)
        else { return nil }
        let count = CMSampleBufferGetNumSamples(sample)
        guard count > 0, let buffer = AVAudioPCMBuffer(pcmFormat: layout, frameCapacity: AVAudioFrameCount(count)) else { return nil }
        buffer.frameLength = AVAudioFrameCount(count)
        guard
            CMSampleBufferCopyPCMDataIntoAudioBufferList(sample, at: 0, frameCount: Int32(count), into: buffer.mutableAudioBufferList) == noErr,
            let floats = buffer.floatChannelData
        else { return nil }
        let used = min(2, Int(layout.channelCount))
        let stride = buffer.stride
        let channels = (0..<used).map { channel in (0..<count).map { floats[channel][$0 * stride] } }
        return Sound(
            rate: UInt32(description.mSampleRate), channels: UInt8(used), packets: cut(channels),
            timeUs: H264.microseconds(CMSampleBufferGetPresentationTimeStamp(sample))
        )
    }

    static func cut(_ channels: [[Float]]) -> [Data] {
        let count = channels.map(\.count).min() ?? 0
        return stride(from: 0, to: count, by: frames).map { start in
            interleaved(channels.map { Array($0[start..<min(start + frames, count)]) })
        }
    }
}
