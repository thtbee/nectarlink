// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation

/// What records: iOS's own recorder, or a made-up one in tests.
@MainActor
protocol RecorderSource: AnyObject {
    func start(to file: URL, told: @escaping @MainActor (SoundNews) -> Void) throws
    func pause()
    func goOn() -> Bool
    func stop()
    /// Seconds recorded, without the pauses.
    var seconds: Double { get }
    /// How loud it is now, from 0 to 1.
    var level: Double { get }
}

@MainActor
final class SystemRecorder: RecorderSource {
    enum Failure: Error { case noMicrophone }

    private var recorder: AVAudioRecorder?
    private var part: SoundSession.Part?
    private var told: @MainActor (SoundNews) -> Void = { _ in }

    func start(to file: URL, told: @escaping @MainActor (SoundNews) -> Void) throws {
        self.told = told
        part = try SoundSession.shared.begin(.record) { [weak self] in self?.note($0) }
        do {
            // Each piece of this kind of file stands by itself, so a cut one still plays.
            let recorder = try AVAudioRecorder(url: file, settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC, AVAudioFileTypeKey: kAudioFileAAC_ADTSType, AVSampleRateKey: 48_000, AVNumberOfChannelsKey: 1,
                AVEncoderBitRateKey: 128_000,
            ])
            recorder.isMeteringEnabled = true
            guard recorder.record() else { throw Failure.noMicrophone }
            self.recorder = recorder
        } catch {
            stop()
            throw error
        }
    }

    func pause() { recorder?.pause() }
    func goOn() -> Bool { recorder?.record() ?? false }

    func stop() {
        recorder?.stop()
        recorder = nil
        SoundSession.shared.end(part)
        part = nil
    }

    var seconds: Double { recorder?.currentTime ?? 0 }

    var level: Double {
        guard let recorder, recorder.isRecording else { return 0 }
        recorder.updateMeters()
        return SoundLevel.shown(decibels: Double(recorder.averagePower(forChannel: 0)))
    }

    private func note(_ news: SoundNews) {
        // iOS paused it already.
        if news == .interrupted { recorder?.pause() }
        told(news)
    }
}

/// Plays one recording at a time.
@MainActor
@Observable
final class RecordingPlayer: NSObject {
    private(set) var playing: UUID?
    @ObservationIgnored private var player: AVAudioPlayer?
    @ObservationIgnored private var part: SoundSession.Part?

    var seconds: Double { player?.currentTime ?? 0 }

    /// False when it can't be played.
    func toggle(_ recording: Recording, at file: URL) -> Bool {
        let wasPlaying = playing == recording.id
        stop()
        guard !wasPlaying else { return true }
        part = try? SoundSession.shared.begin(.play) { [weak self] news in
            // Neither over a call nor out loud when the headphones came off.
            if news == .interrupted || news == .unplugged { self?.stop() }
        }
        guard part != nil, let player = try? AVAudioPlayer(contentsOf: file), player.play() else {
            stop()
            return false
        }
        player.delegate = self
        self.player = player
        playing = recording.id
        return true
    }

    func stop() {
        player?.stop()
        player = nil
        playing = nil
        SoundSession.shared.end(part)
        part = nil
    }
}

extension RecordingPlayer: AVAudioPlayerDelegate {
    nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        Task { @MainActor in self.stop() }
    }
}
