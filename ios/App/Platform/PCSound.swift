// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AVFoundation
import Foundation
import NectarlinkCore
import Synchronization

/// Plays the sound a PC sends. It comes on the core's thread and is played from the audio
/// thread; the main one only starts and stops it.
final class PCSound: Sendable {
    private struct Waiting {
        var buffer: SoundBuffer?
        var isMuted = false
        var level = 0.0
    }

    private let waiting = Mutex(Waiting())
    private let output: Output

    @MainActor
    init() { output = Output() }

    /// Sound from the core: `Event.pcAudioFrame`.
    func take(sampleRate: UInt32, channels: UInt8, pcm: Data) {
        let isNew = waiting.withLock { waiting in
            let isNew = waiting.buffer.map { $0.sampleRate != Double(sampleRate) || $0.channels != Int(channels) } ?? true
            if isNew { waiting.buffer = SoundBuffer(sampleRate: Double(sampleRate), channels: Int(channels)) }
            waiting.level = SoundLevel.shown(pcm: pcm)
            if !waiting.isMuted { waiting.buffer?.add(pcm) }
            return isNew
        }
        guard isNew else { return }
        Task { @MainActor in _ = self.start(sampleRate: Double(sampleRate), channels: Int(channels)) }
    }

    /// How loud what just came is, from 0 to 1.
    var level: Double { waiting.withLock { $0.level } }

    /// Quiet, but it goes on: iOS stops an app in the background that plays nothing at all.
    func mute(_ on: Bool) {
        waiting.withLock { $0.isMuted = on }
    }

    /// Starts before any sound came, while the app is on screen and may. False when it can't.
    @MainActor
    func begin(sampleRate: Double = 48_000, channels: Int = 2) -> Bool {
        waiting.withLock { if $0.buffer == nil { $0.buffer = SoundBuffer(sampleRate: sampleRate, channels: channels) } }
        return start(sampleRate: sampleRate, channels: channels)
    }

    @MainActor
    func stop() {
        waiting.withLock { $0 = Waiting() }
        output.stop()
    }

    /// Again after something interrupted it.
    @MainActor
    func goOn() -> Bool { output.run() }

    /// Called when headphones were pulled out: what was private isn't played out loud.
    @MainActor
    func onUnplugged(_ stopped: @escaping @MainActor () -> Void) {
        output.heard = { if $0 == .unplugged { stopped() } }
    }

    @MainActor
    func onNews(_ heard: @escaping @MainActor (SoundNews) -> Void) { output.heard = heard }

    @MainActor
    private func start(sampleRate: Double, channels: Int) -> Bool {
        guard waiting.withLock({ $0.buffer != nil }) else { return false }
        return output.start(sampleRate: sampleRate, channels: channels) { [weak self] count, outputs in
            self?.waiting.withLock { $0.buffer?.read(count, into: outputs) }
        }
    }

    @MainActor
    private final class Output {
        typealias Read = @Sendable (Int, [UnsafeMutableBufferPointer<Float>]) -> Void

        var heard: @MainActor (SoundNews) -> Void = { _ in }
        private var engine: AVAudioEngine?
        private var part: SoundSession.Part?
        private var watch: (any NSObjectProtocol)?
        private var source: (format: AVAudioFormat, read: Read)?

        func start(sampleRate: Double, channels: Int, read: @escaping Read) -> Bool {
            guard let format = AVAudioFormat(standardFormatWithSampleRate: sampleRate, channels: AVAudioChannelCount(min(channels, 2))) else { return false }
            source = (format, read)
            if part == nil { part = try? SoundSession.shared.begin(.play) { [weak self] in self?.note($0) } }
            return run()
        }

        /// A new engine for what there is to play: iOS stops an old one with every change of the
        /// headphones or of its sound setup.
        func run() -> Bool {
            halt()
            guard part != nil, let source else { return false }
            let engine = AVAudioEngine()
            let node = Self.source(source.format, source.read)
            engine.attach(node)
            engine.connect(node, to: engine.mainMixerNode, format: source.format)
            do { try engine.start() } catch { return false }
            self.engine = engine
            watch = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
                MainActor.assumeIsolated {
                    // One that still runs has taken the change by itself.
                    if self?.engine?.isRunning == false { _ = self?.run() }
                }
            }
            return true
        }

        private func note(_ news: SoundNews) {
            switch news {
            case .interrupted: halt()
            case .over(goesOn: true), .reset: _ = run()
            case .over, .unplugged: break
            }
            heard(news)
        }

        /// Made off the main actor: iOS calls it on the audio thread.
        nonisolated private static func source(_ format: AVAudioFormat, _ read: @escaping Read) -> AVAudioSourceNode {
            AVAudioSourceNode(format: format) { _, _, count, list in
                let buffers = UnsafeMutableAudioBufferListPointer(list)
                read(Int(count), buffers.map { UnsafeMutableBufferPointer<Float>($0) })
                return noErr
            }
        }

        private func halt() {
            if let watch { NotificationCenter.default.removeObserver(watch) }
            watch = nil
            engine?.stop()
            engine = nil
        }

        func stop() {
            halt()
            source = nil
            SoundSession.shared.end(part)
            part = nil
        }
    }
}
