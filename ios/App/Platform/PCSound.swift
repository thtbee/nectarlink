// SPDX-License-Identifier: GPL-3.0-or-later

import AVFoundation
import Foundation
import NectarlinkCore
import Synchronization

/// Plays the sound a PC sends. It comes on the core's thread and is played from the audio
/// thread; the main one only starts and stops it.
final class PCSound: Sendable {
    private let buffer = Mutex<SoundBuffer?>(nil)
    private let output: Output

    @MainActor
    init() { output = Output() }

    /// Sound from the core: `Event.pcAudioFrame`.
    func take(sampleRate: UInt32, channels: UInt8, pcm: Data) {
        let isNew = buffer.withLock { buffer in
            let isNew = buffer.map { $0.sampleRate != Double(sampleRate) || $0.channels != Int(channels) } ?? true
            if isNew { buffer = SoundBuffer(sampleRate: Double(sampleRate), channels: Int(channels)) }
            buffer?.add(pcm)
            return isNew
        }
        guard isNew else { return }
        Task { @MainActor in self.start(sampleRate: Double(sampleRate), channels: Int(channels)) }
    }

    @MainActor
    func stop() {
        buffer.withLock { $0 = nil }
        output.stop()
    }

    /// Called when headphones were pulled out: what was private isn't played out loud.
    @MainActor
    func onUnplugged(_ stopped: @escaping @MainActor () -> Void) { output.unplugged = stopped }

    @MainActor
    private func start(sampleRate: Double, channels: Int) {
        guard buffer.withLock({ $0 != nil }) else { return }
        output.start(sampleRate: sampleRate, channels: channels) { [weak self] count, outputs in
            self?.buffer.withLock { $0?.read(count, into: outputs) }
        }
    }

    @MainActor
    private final class Output {
        var unplugged: () -> Void = {}
        private var engine: AVAudioEngine?
        private var watch: (any NSObjectProtocol)?

        func start(sampleRate: Double, channels: Int, read: @escaping @Sendable (Int, [UnsafeMutableBufferPointer<Float>]) -> Void) {
            stop()
            guard let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: AVAudioChannelCount(min(channels, 2))) else { return }
            let session = AVAudioSession.sharedInstance()
            try? session.setCategory(.playback, mode: .default)
            try? session.setPreferredIOBufferDuration(0.01)
            try? session.setActive(true)
            let engine = AVAudioEngine()
            let source = Self.source(format, read)
            engine.attach(source)
            engine.connect(source, to: engine.mainMixerNode, format: format)
            do { try engine.start() } catch { return }
            self.engine = engine
            watch = NotificationCenter.default.addObserver(forName: AVAudioSession.routeChangeNotification, object: nil, queue: .main) { [weak self] note in
                guard note.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue else { return }
                MainActor.assumeIsolated { self?.unplugged() }
            }
        }

        /// Made off the main actor: iOS calls it on the audio thread.
        nonisolated private static func source(
            _ format: AVAudioFormat, _ read: @escaping @Sendable (Int, [UnsafeMutableBufferPointer<Float>]) -> Void
        ) -> AVAudioSourceNode {
            AVAudioSourceNode(format: format) { _, _, count, list in
                let buffers = UnsafeMutableAudioBufferListPointer(list)
                read(Int(count), buffers.map { UnsafeMutableBufferPointer<Float>($0) })
                return noErr
            }
        }

        func stop() {
            if let watch { NotificationCenter.default.removeObserver(watch) }
            watch = nil
            guard let engine else { return }
            engine.stop()
            self.engine = nil
            try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        }
    }
}
