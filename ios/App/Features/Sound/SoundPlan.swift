// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation

/// What a part of the app does with sound.
enum SoundUse: Equatable, Sendable {
    /// Plays: the PC's sound, a recording.
    case play
    /// Records as it is.
    case record
    /// Records for somebody who listens: without what the iPhone itself plays.
    case talk
}

/// How iOS has to be set up for everything the app does with sound at the moment.
struct SoundPlan: Equatable, Sendable {
    var records: Bool
    /// A voice for somebody else: iOS then takes out echo and noise.
    var isVoice: Bool

    /// Nothing, when nobody needs any.
    init?(_ uses: some Sequence<SoundUse>) {
        let uses = Array(uses)
        guard !uses.isEmpty else { return nil }
        records = uses.contains { $0 != .play }
        // A recording is meant to sound like the room, so it wins over the echo.
        isVoice = uses.contains(.talk) && !uses.contains(.record)
    }
}

/// What happens to sound from outside the app.
enum SoundNews: Equatable, Sendable {
    /// A call, or another app that wants all of it.
    case interrupted
    /// It's over, and whether iOS thinks it should go on by itself.
    case over(goesOn: Bool)
    /// The headphones are gone, so it would come out loud now.
    case unplugged
    /// Whatever ran has to be started again.
    case reset
}

/// The microphone's sound in the pieces a PC takes: ten milliseconds of 16-bit samples at
/// 48 kHz (docs/protocol/mic.md). Whatever is left over waits for the next.
struct MicPackets: Sendable {
    static let rate = 48_000
    static let samples = rate / 100

    private var waiting: [Int16] = []
    private(set) var sent: UInt64 = 0
    /// How loud the last pieces were, from 0 to 1.
    private(set) var level = 0.0

    struct Packet: Equatable, Sendable {
        var timeUs: UInt64
        var data: Data
    }

    mutating func add(_ samples: some Collection<Float>) -> [Packet] {
        guard !samples.isEmpty else { return [] }
        level = SoundLevel.shown(samples)
        waiting.reserveCapacity(waiting.count + samples.count)
        for sample in samples { waiting.append(Self.pcm(sample)) }
        var packets: [Packet] = []
        var at = 0
        while waiting.count - at >= Self.samples {
            var data = Data(capacity: Self.samples * 2)
            for sample in waiting[at..<(at + Self.samples)] {
                withUnsafeBytes(of: sample.littleEndian) { data.append(contentsOf: $0) }
            }
            packets.append(Packet(timeUs: sent * 1_000_000 / UInt64(Self.rate), data: data))
            sent += UInt64(Self.samples)
            at += Self.samples
        }
        waiting.removeFirst(at)
        return packets
    }

    /// Too loud is cut, not turned around, and what isn't a number is silence.
    static func pcm(_ sample: Float) -> Int16 {
        guard sample.isFinite else { return 0 }
        return Int16((min(max(sample, -1), 1) * 32767).rounded())
    }
}

enum SoundLevel {
    /// The quietest a meter still shows, in decibels under the loudest there is.
    static let floor = -50.0

    /// From 0 to 1, in even steps for the ear.
    static func shown(_ samples: some Collection<Float>) -> Double {
        guard !samples.isEmpty else { return 0 }
        let sum = samples.reduce(0.0) { $1.isFinite ? $0 + Double($1) * Double($1) : $0 }
        return shown(decibels: 10 * log10(max(sum / Double(samples.count), 1e-12)))
    }

    static func shown(decibels: Double) -> Double {
        guard decibels.isFinite else { return 0 }
        return min(max((decibels - floor) / -floor, 0), 1)
    }
}

extension SoundLevel {
    /// The same for a PC's 16-bit sound, whatever its channels. Every eighth sample is enough.
    static func shown(pcm: Data) -> Double {
        let count = pcm.count / 2
        guard count > 0 else { return 0 }
        return pcm.withUnsafeBytes { bytes in
            shown(stride(from: 0, to: count, by: 8).map { Float(Int16(littleEndian: bytes.loadUnaligned(fromByteOffset: $0 * 2, as: Int16.self))) / 32768 })
        }
    }
}
