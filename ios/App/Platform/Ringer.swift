// SPDX-License-Identifier: GPL-3.0-or-later
import AudioToolbox
import AVFoundation
import os

/// Rings so the iPhone can be found, also with its silent switch on. For a minute at most.
/// iOS lets no app turn the volume up.
actor Ringer {
    static let limit = Duration.seconds(60)
    private static let log = Logger(subsystem: "app.nectarlink", category: "ringer")

    private var player: AVAudioPlayer?
    private var ringing: Task<Void, Never>?

    /// Starts, or goes on for another minute. `ended` is called when the time is up.
    func start(ended: @escaping @Sendable () -> Void) {
        ringing?.cancel()
        if player == nil { player = makePlayer() }
        ringing = Task {
            let clock = ContinuousClock()
            let end = clock.now + Self.limit
            while clock.now < end {
                AudioServicesPlaySystemSound(kSystemSoundID_Vibrate)
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
            }
            silence()
            ended()
        }
    }

    func stop() {
        ringing?.cancel()
        silence()
    }

    private func silence() {
        ringing = nil
        guard let player else { return }
        player.stop()
        self.player = nil
        // Lets the music that was playing go on.
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    private func makePlayer() -> AVAudioPlayer? {
        do {
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .default)
            try AVAudioSession.sharedInstance().setActive(true)
            let player = try AVAudioPlayer(data: Self.tone())
            player.numberOfLoops = -1
            player.volume = 1
            player.play()
            return player
        } catch {
            Self.log.error("can't ring: \(error.localizedDescription, privacy: .public)")
            return nil
        }
    }

    /// A second of sound to repeat: three short rising notes, then quiet. A WAV file, 16-bit mono.
    static func tone(rate: Int = 22_050) -> Data {
        let notes: [(start: Double, frequency: Double)] = [(0, 880), (0.16, 1109), (0.32, 1319)]
        let length = 0.14
        var samples = [Int16](repeating: 0, count: rate)
        for note in notes {
            for index in 0..<Int(length * Double(rate)) {
                let time = Double(index) / Double(rate)
                // Fades in and out, so it doesn't click.
                let level = min(1, min(time, length - time) / 0.01)
                let wave = sin(2 * .pi * note.frequency * time) + 0.3 * sin(4 * .pi * note.frequency * time)
                samples[Int(note.start * Double(rate)) + index] = Int16(wave / 1.3 * level * 32_000)
            }
        }
        func bytes<T: FixedWidthInteger>(_ value: T) -> Data { withUnsafeBytes(of: value.littleEndian) { Data($0) } }
        let size = UInt32(samples.count * 2)
        var file = Data("RIFF".utf8) + bytes(36 + size) + Data("WAVEfmt ".utf8)
        file += bytes(UInt32(16)) + bytes(UInt16(1)) + bytes(UInt16(1))
        file += bytes(UInt32(rate)) + bytes(UInt32(rate * 2)) + bytes(UInt16(2)) + bytes(UInt16(16))
        file += Data("data".utf8) + bytes(size)
        for sample in samples { file += bytes(sample) }
        return file
    }
}
