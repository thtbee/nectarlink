// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#if DEBUG
import Foundation
import NectarlinkCore

/// Made-up states of the sound pages for UI tests, asked for with `-nl-sound <state>` next to
/// `-nl-ui-test connected`. The app you install has none of it.
@MainActor
enum SoundPreview {
    enum State: String {
        /// Nothing runs yet. Everything then goes through.
        case ready
        /// A PC asks for the microphone.
        case asked
        case refused
        /// The recorder's list, with a few in it.
        case recordings
    }

    static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-sound"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    private final class Speaker: SpeakerOutput {
        func begin() -> Bool { true }
        func goOn() -> Bool { true }
        func mute(_ on: Bool) {}
        func stop() {}
        func onNews(_ heard: @escaping @MainActor (SoundNews) -> Void) {}
        var taker: @Sendable (UInt32, UInt8, Data) -> Void { { _, _, _ in } }
        let level = 0.6
    }

    private final class Mic: MicSource {
        func start(take: @escaping @Sendable ([Float]) -> Void, told: @escaping @MainActor (SoundNews) -> Void) throws {
            take((0..<960).map { Float(sin(Double($0) / 20)) * 0.3 })
        }
        func goOn() -> Bool { true }
        func stop() {}
    }

    private final class Source: RecorderSource {
        private var began: Date?
        private var before = 0.0
        func start(to file: URL, told: @escaping @MainActor (SoundNews) -> Void) throws {
            try Data("sound".utf8).write(to: file)
            before = 62
            began = .now
        }
        func pause() {
            before = seconds
            began = nil
        }
        func goOn() -> Bool {
            began = .now
            return true
        }
        func stop() { pause() }
        var seconds: Double { before + (began.map { Date.now.timeIntervalSince($0) } ?? 0) }
        let level = 0.55
    }

    static func center() -> SoundCenter? {
        guard ScreenStates.isActive, let state = requested() else { return nil }
        let folder = URL.temporaryDirectory.appending(path: "recordings", directoryHint: .isDirectory)
        try? FileManager.default.removeItem(at: folder)
        let store = RecordingStore(folder: folder, wrap: { part, whole in
            try FileManager.default.copyItem(at: part, to: whole)
            return 74
        }, measure: { _ in 74 })
        let allows: @MainActor () async -> Bool = { state != .refused }
        return SoundCenter(speaker: PCSpeaker(output: Speaker()), mic: MicCenter(mic: Mic(), access: allows), recorder: Recorder(source: Source(), store: store, access: allows))
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        guard let state = requested(), let pc = model.pc else { return }
        let center = SoundCenter.shared
        center.attach(model, ask: { _ in }, askIsOver: { _ in }, stopped: { _, _ in }, workEnded: {})
        if ScreenStates.value(after: "-nl-ui-open") == nil { router.jump(to: .home, .sound(pc.id)) }
        switch state {
        case .ready, .refused: break
        case .asked: center.mic.requested(by: pc.id)
        case .recordings: Task { await fill(center.recorder.store, pc.id) }
        }
    }

    private static func fill(_ store: RecordingStore, _ pc: String) async {
        await store.open()
        let day = Date(timeIntervalSince1970: 1_797_000_000)
        let kinds: [(Recording.Delivery, [Recording.Marker])] = [
            (.sent, []), (.waiting, [.init(atMs: 4_200, label: nil), .init(atMs: 18_500, label: "Prices")]), (.denied, []), (.failed, []),
        ]
        for (number, (delivery, markers)) in kinds.enumerated() {
            let made = day.addingTimeInterval(Double(number) * 86_400)
            guard let (name, part) = try? store.begin(at: made, for: pc) else { continue }
            try? Data(count: 900_000 * (number + 1)).write(to: part)
            store.note(name, pc: pc, markers: markers)
            if let item = try? await store.finish(name, at: made) { store.update(item.id) { $0.delivery = delivery } }
        }
    }
}
#endif
