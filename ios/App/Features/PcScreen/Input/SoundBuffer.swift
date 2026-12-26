// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation

/// A PC's sound waiting to be played. Wi-Fi brings it unevenly, so a little is gathered first; and
/// what piles up beyond that is dropped, so the sound never falls behind the picture.
struct SoundBuffer: Sendable {
    /// Gathered before playing, at the start and after it ran dry.
    static let cushion = 0.05
    /// The most that waits, in cushions.
    static let most = 3

    let sampleRate: Double
    let channels: Int

    /// Samples of all channels, one after the other as they're heard.
    private var samples: [Float] = []
    private var head = 0
    private var isGathering = true

    init(sampleRate: Double, channels: Int) {
        self.sampleRate = sampleRate
        self.channels = max(channels, 1)
    }

    /// Frames that wait: one sample of each channel.
    var frames: Int { (samples.count - head) / channels }

    private var cushionFrames: Int { Int(sampleRate * Self.cushion) }

    /// 16-bit sound, little-endian, the channels taking turns.
    mutating func add(_ pcm: Data) {
        let whole = pcm.count / 2 / channels * channels
        guard whole > 0 else { return }
        if head > 0 {
            samples.removeFirst(head)
            head = 0
        }
        pcm.withUnsafeBytes { bytes in
            for index in 0..<whole {
                let value = Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: index * 2, as: Int16.self))
                samples.append(Float(value) / 32768)
            }
        }
        let extra = frames - cushionFrames * Self.most
        if extra > 0 { head += extra * channels }
    }

    /// Fills `count` frames, one buffer for each channel; silence where there's no sound.
    mutating func read(_ count: Int, into outputs: [UnsafeMutableBufferPointer<Float>]) {
        if isGathering, frames >= cushionFrames { isGathering = false }
        let ready = isGathering ? 0 : min(count, frames)
        for frame in 0..<ready {
            for (channel, output) in outputs.enumerated() where frame < output.count {
                output[frame] = samples[head + min(channel, channels - 1)]
            }
            head += channels
        }
        for output in outputs {
            for frame in min(ready, output.count)..<min(count, output.count) { output[frame] = 0 }
        }
        if ready < count { isGathering = true }
    }
}
