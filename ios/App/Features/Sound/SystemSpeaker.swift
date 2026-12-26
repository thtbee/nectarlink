// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import MediaPlayer

/// The PC's sound through `PCSound`.
@MainActor
final class SystemSpeaker: SpeakerOutput {
    private let sound = PCSound()

    func begin() -> Bool { sound.begin() }
    func goOn() -> Bool { sound.goOn() }
    func mute(_ on: Bool) { sound.mute(on) }
    func stop() { sound.stop() }
    func onNews(_ heard: @escaping @MainActor (SoundNews) -> Void) { sound.onNews(heard) }
    var taker: @Sendable (UInt32, UInt8, Data) -> Void { { [sound] rate, channels, pcm in sound.take(sampleRate: rate, channels: channels, pcm: pcm) } }
    var level: Double { sound.level }
}

/// The PC's sound on the lock screen and in Control Center: whose it is, pause and play.
@MainActor
final class SpeakerLockScreen {
    private let speaker: PCSpeaker
    private let name: @MainActor (String) -> String
    private var isSetUp = false

    init(_ speaker: PCSpeaker, name: @escaping @MainActor (String) -> String) {
        self.speaker = speaker
        self.name = name
        speaker.changed = { [weak self] in self?.show() }
    }

    private func show() {
        let center = MPNowPlayingInfoCenter.default()
        guard let pc = speaker.pc else {
            guard isSetUp else { return }
            isSetUp = false
            center.nowPlayingInfo = nil
            center.playbackState = .stopped
            let commands = MPRemoteCommandCenter.shared()
            for command in [commands.playCommand, commands.pauseCommand, commands.togglePlayPauseCommand] { command.removeTarget(nil) }
            return
        }
        setUp()
        let isPlaying = if case .playing = speaker.phase { true } else { false }
        center.nowPlayingInfo = [
            MPMediaItemPropertyTitle: String(localized: "speaker.title", defaultValue: "PC sound"),
            MPMediaItemPropertyArtist: name(pc),
            MPNowPlayingInfoPropertyIsLiveStream: true,
            MPNowPlayingInfoPropertyPlaybackRate: isPlaying ? 1 : 0,
        ]
        center.playbackState = isPlaying ? .playing : .paused
    }

    private func setUp() {
        guard !isSetUp else { return }
        isSetUp = true
        let commands = MPRemoteCommandCenter.shared()
        // iOS calls these on the main thread.
        commands.pauseCommand.addTarget { [weak self] _ in MainActor.assumeIsolated { self?.speaker.quiet(true) }; return .success }
        commands.playCommand.addTarget { [weak self] _ in MainActor.assumeIsolated { self?.speaker.quiet(false) }; return .success }
        commands.togglePlayPauseCommand.addTarget { [weak self] _ in
            MainActor.assumeIsolated {
                guard let speaker = self?.speaker else { return }
                if case .playing = speaker.phase { speaker.quiet(true) } else { speaker.quiet(false) }
            }
            return .success
        }
    }
}
