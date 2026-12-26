// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import os

/// iOS has one sound setup for the whole app. Here it's shared: the PC's sound, the
/// microphone and the recorder can run together, and none ends another's.
@MainActor
final class SoundSession {
    static let shared = SoundSession()

    /// Somebody's part in it, until it's given back with `end`.
    struct Part: Hashable, Sendable { fileprivate let id = UUID() }

    private struct Holder {
        var use: SoundUse
        var told: @MainActor (SoundNews) -> Void
    }

    private var holders: [Part: Holder] = [:]
    private var plan: SoundPlan?
    private var observers: [any NSObjectProtocol] = []
    private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    /// `told` hears what happens to sound from outside, as long as the part isn't given back.
    func begin(_ use: SoundUse, told: @escaping @MainActor (SoundNews) -> Void) throws -> Part {
        observe()
        let part = Part()
        holders[part] = Holder(use: use, told: told)
        do {
            try apply()
        } catch {
            Self.log.error("no sound: \((error as NSError).code, privacy: .public)")
            holders[part] = nil
            try? apply()
            throw error
        }
        return part
    }

    func end(_ part: Part?) {
        guard let part, holders.removeValue(forKey: part) != nil else { return }
        try? apply()
    }

    /// For something short that set sound up by itself: ringing, dictating. What was playing
    /// before goes on, in this app or in another.
    nonisolated static func letGo() {
        Task { @MainActor in
            shared.plan = nil
            try? shared.apply()
            shared.tell(.reset)
        }
    }

    private func apply() throws {
        let session = AVAudioSession.sharedInstance()
        guard let new = SoundPlan(holders.values.map(\.use)) else {
            plan = nil
            try session.setActive(false, options: .notifyOthersOnDeactivation)
            return
        }
        if new != plan {
            if new.records {
                // Without the speaker as its choice, sound would come out of the earpiece.
                try session.setCategory(
                    .playAndRecord, mode: new.isVoice ? .voiceChat : .default, options: [.defaultToSpeaker, .allowBluetoothHFP, .allowBluetoothA2DP]
                )
                try? session.setPreferredSampleRate(Double(MicPackets.rate))
            } else {
                try session.setCategory(.playback, mode: .default)
            }
            try? session.setPreferredIOBufferDuration(0.01)
            plan = new
        }
        try session.setActive(true)
    }

    private func tell(_ news: SoundNews) {
        for holder in Array(holders.values) { holder.told(news) }
    }

    private func observe() {
        guard observers.isEmpty else { return }
        let center = NotificationCenter.default
        observers = [
            center.addObserver(forName: AVAudioSession.interruptionNotification, object: nil, queue: .main) { [weak self] note in
                guard let news = Self.interruption(note.userInfo) else { return }
                MainActor.assumeIsolated {
                    if case .over(goesOn: true) = news { try? self?.apply() }
                    self?.tell(news)
                }
            },
            center.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
                let reason = note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
                guard reason == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
                MainActor.assumeIsolated { self?.tell(.unplugged) }
            },
            center.addObserver(forName: AVAudioSession.mediaServicesWereResetNotification, object: nil, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    self?.plan = nil
                    try? self?.apply()
                    self?.tell(.reset)
                }
            },
        ]
    }

    nonisolated static func interruption(_ info: [AnyHashable: Any]?) -> SoundNews? {
        guard let raw = info?[AVAudioSessionInterruptionTypeKey] as? UInt, let kind = AVAudioSession.InterruptionType(rawValue: raw) else { return nil }
        switch kind {
        case .began: return .interrupted
        case .ended:
            let options = AVAudioSession.InterruptionOptions(rawValue: info?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0)
            return .over(goesOn: options.contains(.shouldResume))
        @unknown default: return nil
        }
    }
}
