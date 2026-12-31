// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Observation

/// The three things the app does with sound, made once and wired to the rest of the app.
@MainActor
final class SoundCenter {
    static let shared: SoundCenter = {
        #if DEBUG
        if let made = SoundPreview.center() { return made }
        #endif
        return SoundCenter(
            speaker: PCSpeaker(output: SystemSpeaker()), mic: MicCenter(mic: SystemMic()),
            recorder: Recorder(source: SystemRecorder(), store: .shared)
        )
    }()

    let speaker: PCSpeaker
    let mic: MicCenter
    let recorder: Recorder
    private var lockScreen: SpeakerLockScreen?
    private let micLive = SoundLive(), recorderLive = SoundLive()

    var holdsNodeAwake: Bool { speaker.holdsNodeAwake || mic.holdsNodeAwake || recorder.holdsNodeAwake }

    init(speaker: PCSpeaker, mic: MicCenter, recorder: Recorder) {
        self.speaker = speaker
        self.mic = mic
        self.recorder = recorder
    }

    func attach(
        _ model: AppModel, ask: @escaping @MainActor (String) -> Void, askIsOver: @escaping @MainActor (String) -> Void,
        stopped: @escaping @MainActor (_ pc: String, _ why: String) -> Void, workEnded: @escaping @MainActor () -> Void
    ) {
        // One of them may end while another goes on.
        let ended: @MainActor () -> Void = { [weak self] in if self?.holdsNodeAwake != true { workEnded() } }
        speaker.attach(model, workEnded: ended)
        mic.attach(model, ask: ask, askIsOver: askIsOver, stopped: stopped, workEnded: ended)
        recorder.attach(model, workEnded: ended)
        let name: @MainActor (String) -> String = { model.pc($0)?.name ?? String(localized: "problem.your_pc", defaultValue: "Your PC") }
        lockScreen = SpeakerLockScreen(speaker, name: name)
        SoundLive.clearOld()
        SoundDesk.stop = { [mic, recorder] kind in
            switch kind {
            case .microphone: await mic.stop()
            case .recorder: await recorder.stop()
            }
        }
        SoundDesk.pause = { [recorder] in recorder.phase == .recording ? recorder.pause() : recorder.goOn() }
        follow(name)
        Task { await recorder.store.open() }
    }

    /// Each change of the microphone or the recorder, on the lock screen.
    private func follow(_ name: @escaping @MainActor (String) -> String) {
        withObservationTracking {
            showMic(name)
            showRecorder(name)
        } onChange: { [weak self] in
            Task { @MainActor in self?.follow(name) }
        }
    }

    private func showMic(_ name: @MainActor (String) -> String) {
        guard let pc = mic.pc, let since = mic.since else { return micLive.end() }
        let isInterrupted = if case .interrupted = mic.phase { true } else { false }
        micLive.show(.microphone, pcName: name(pc), .init(since: since, seconds: 0, isInterrupted: isInterrupted))
    }

    private func showRecorder(_ name: @MainActor (String) -> String) {
        guard let pc = recorder.pc, [.recording, .paused, .interrupted].contains(recorder.phase) else { return recorderLive.end() }
        let seconds = recorder.seconds
        recorderLive.show(.recorder, pcName: name(pc), .init(
            since: recorder.phase == .recording ? Date.now.addingTimeInterval(-seconds) : nil, seconds: seconds, isInterrupted: recorder.phase == .interrupted
        ))
    }
}
