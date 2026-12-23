// SPDX-License-Identifier: GPL-3.0-or-later

import AVFAudio
import NectarlinkDesign
import Observation
import Speech
import SwiftUI
import Synchronization

/// Speaks into the field that's open on the PC: what's said is turned into text here, on the
/// iPhone where its language allows, and typed there sentence by sentence.
@MainActor
@Observable
final class Dictation {
    enum Problem: Equatable {
        case microphone, speech, unavailable, nothingHeard, failed

        var text: String {
            switch self {
            case .microphone: String(localized: "dictate.microphone", defaultValue: "Allow the microphone for NectarLink in iPhone Settings.")
            case .speech: String(localized: "dictate.speech", defaultValue: "Allow speech recognition for NectarLink in iPhone Settings.")
            case .unavailable: String(localized: "dictate.unavailable", defaultValue: "Dictation isn't available in this language right now.")
            case .nothingHeard: String(localized: "dictate.nothing", defaultValue: "Nothing was heard. Try again.")
            case .failed: String(localized: "dictate.failed", defaultValue: "Dictation stopped. Try again.")
            }
        }

        var isInSettings: Bool { self == .microphone || self == .speech }
    }

    enum State: Equatable {
        case idle
        case starting
        /// `soFar` is what was understood so far.
        case listening(soFar: String)
        case typed(String)
        case problem(Problem)
    }

    private(set) var state = State.idle
    var isOn: Bool {
        switch state {
        case .starting, .listening: true
        case .idle, .typed, .problem: false
        }
    }

    @ObservationIgnored private var joiner = UtteranceJoiner()
    @ObservationIgnored private var engine: SpeechEngine?
    @ObservationIgnored private var listening: Task<Void, Never>?

    /// Something else was typed in between: the next sentence starts without a space.
    func startOver() { joiner.reset() }

    func toggle(type: @escaping @MainActor (String) -> Void) {
        if isOn { finish() } else { start(type) }
    }

    /// Done speaking: what's still being understood comes, then it ends.
    func finish() {
        if let engine { engine.finish() } else { stop() }
    }

    /// Ends at once: the screen or the PC is gone.
    func stop() {
        listening?.cancel()
        listening = nil
        engine?.stop()
        engine = nil
        if isOn { state = .idle }
    }

    private func start(_ type: @escaping @MainActor (String) -> Void) {
        state = .starting
        listening = Task {
            if let problem = await Self.missing() {
                state = .problem(problem)
                return
            }
            guard !Task.isCancelled else { return }
            let engine: SpeechEngine
            do {
                engine = try SpeechEngine()
            } catch {
                state = .problem((error as? SpeechEngine.Unavailable) == nil ? .failed : .unavailable)
                return
            }
            self.engine = engine
            state = .listening(soFar: "")
            var said = ""
            var failed = false
            for await event in engine.events {
                switch event {
                case let .heard(text):
                    said = text
                    state = .listening(soFar: UtteranceJoiner.clean(text))
                case let .ended(error): failed = error
                }
            }
            guard !Task.isCancelled else { return }
            self.engine = nil
            let text = joiner.next(said)
            if text.isEmpty {
                state = .problem(failed ? .failed : .nothingHeard)
            } else {
                type(text)
                state = .typed(text.trimmingCharacters(in: .whitespaces))
            }
        }
    }

    /// Asks iOS for what's needed, the first time it's used.
    private static func missing() async -> Problem? {
        guard await AVAudioApplication.requestRecordPermission() else { return .microphone }
        let status = await withCheckedContinuation { (answer: CheckedContinuation<SFSpeechRecognizerAuthorizationStatus, Never>) in
            SFSpeechRecognizer.requestAuthorization { @Sendable in answer.resume(returning: $0) }
        }
        return status == .authorized ? nil : .speech
    }
}

/// The microphone and Apple's recognizer for one stretch of speech. Its callbacks come on threads
/// of their own.
private final class SpeechEngine: Sendable {
    enum Event: Sendable {
        case heard(String)
        case ended(error: Bool)
    }

    struct Unavailable: Error {}

    /// Only touched under the lock.
    private struct Parts: @unchecked Sendable {
        var audio: AVAudioEngine?
        var request: SFSpeechAudioBufferRecognitionRequest?
        var task: SFSpeechRecognitionTask?
        var silence: Task<Void, Never>?
    }

    let events: AsyncStream<Event>
    private let out: AsyncStream<Event>.Continuation
    private let parts = Mutex(Parts())

    /// A pause this long ends the sentence, as with the keyboard's own dictation.
    private static let pause = Duration.seconds(2.5)

    init() throws {
        (events, out) = AsyncStream.makeStream(of: Event.self)
        guard let recognizer = SFSpeechRecognizer(), recognizer.isAvailable else { throw Unavailable() }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .measurement, options: .duckOthers)
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        var isRunning = false
        // Whatever was playing goes on when this comes to nothing.
        defer { if !isRunning { try? session.setActive(false, options: .notifyOthersOnDeactivation) } }

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        request.addsPunctuation = true
        // What's said stays on the iPhone where it can.
        request.requiresOnDeviceRecognition = recognizer.supportsOnDeviceRecognition
        let audio = AVAudioEngine()
        let format = audio.inputNode.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Unavailable() }
        nonisolated(unsafe) let sink = request
        audio.inputNode.installTap(onBus: 0, bufferSize: 1024, format: format) { @Sendable buffer, _ in sink.append(buffer) }
        audio.prepare()
        try audio.start()
        let task = recognizer.recognitionTask(with: request) { @Sendable [weak self] result, error in
            let text = result?.bestTranscription.formattedString
            let isFinal = result?.isFinal ?? false
            self?.heard(text, isFinal: isFinal, failed: error != nil)
        }
        parts.withLock { $0 = Parts(audio: audio, request: request, task: task, silence: nil) }
        isRunning = true
        waitForSilence(.seconds(8))
    }

    private func heard(_ text: String?, isFinal: Bool, failed: Bool) {
        if let text, !text.isEmpty { out.yield(.heard(text)) }
        if isFinal || failed { end(error: failed && !isFinal) } else if text != nil { waitForSilence(Self.pause) }
    }

    private func waitForSilence(_ time: Duration) {
        let waiting = Task { [weak self] in
            guard (try? await Task.sleep(for: time)) != nil else { return }
            self?.finish()
        }
        parts.withLock {
            $0.silence?.cancel()
            $0.silence = waiting
        }
    }

    /// No more sound: the recognizer gives its last word.
    func finish() {
        parts.withLock {
            $0.silence?.cancel()
            $0.audio?.stop()
            $0.audio?.inputNode.removeTap(onBus: 0)
            $0.audio = nil
            $0.request?.endAudio()
        }
        // Should it never answer, what was understood so far counts.
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(3))
            self?.end(error: false)
        }
    }

    func stop() { end(error: false) }

    private func end(error: Bool) {
        let isFirst = parts.withLock { parts in
            guard parts.request != nil else { return false }
            parts.silence?.cancel()
            parts.audio?.stop()
            parts.audio?.inputNode.removeTap(onBus: 0)
            parts.task?.cancel()
            parts = Parts()
            return true
        }
        guard isFirst else { return }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        out.yield(.ended(error: error))
        out.finish()
    }
}

extension EnvironmentValues {
    /// One dictation for all of Remote's pages: it goes on while switching between them.
    @Entry var dictation: Dictation? = nil
}

struct DictateButton: View {
    let session: RemoteSession?
    let pc: PC
    @Environment(\.dictation) private var dictation

    var body: some View {
        if let dictation {
            NLIconButton(
                dictation.isOn ? .check : .mic,
                label: dictation.isOn
                    ? String(localized: "dictate.stop", defaultValue: "Done speaking")
                    : String(localized: "dictate.start", defaultValue: "Dictate"),
                kind: dictation.isOn ? .primary : .secondary
            ) {
                dictation.toggle { session?.say($0) }
            }
            .accessibilityIdentifier("remote.dictate")
            .sensoryFeedback(.start, trigger: dictation.isOn) { !$0 && $1 }
            .onChange(of: session == nil) { _, isGone in if isGone { dictation.stop() } }
        }
    }
}

/// What dictation is doing, under the pads: only there while there's something to say.
struct DictationLine: View {
    let session: RemoteSession?
    let pc: PC
    @Environment(\.dictation) private var dictation
    @Environment(\.nlTheme) private var theme

    var body: some View {
        Group {
            switch dictation?.state ?? .idle {
            case .idle: EmptyView()
            case .starting, .listening(soFar: ""): line(String(localized: "dictate.listening", defaultValue: "Listening. Speak now."))
            case let .listening(soFar): line(soFar)
            case let .typed(text): line(String(localized: "dictate.typed", defaultValue: "Typed on \(pc.name): \(text)"))
            case let .problem(problem):
                NLNotice(
                    problem.text, kind: .warning,
                    button: problem.isInSettings ? String(localized: "settings.open_ios", defaultValue: "Open Settings") : nil
                ) { PhoneSettings.open() }
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("remote.dictation")
    }

    private func line(_ text: String) -> some View {
        NLText(text, .callout, isName: true)
            .foregroundStyle(theme.colors.text)
            .lineLimit(3)
            .truncationMode(.head)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(NLSpace.sm)
            .nlCardBackground()
    }
}
