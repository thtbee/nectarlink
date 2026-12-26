// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AVFoundation
import Foundation
import Synchronization
import os

/// Where the microphone's sound comes from: iOS's, or a made-up one in tests.
@MainActor
protocol MicSource: AnyObject {
    /// `take` gets the samples on a thread of its own: 48 kHz, one channel.
    func start(take: @escaping @Sendable ([Float]) -> Void, told: @escaping @MainActor (SoundNews) -> Void) throws
    /// Again, after something interrupted it.
    func goOn() -> Bool
    func stop()
}

/// The iPhone's microphone, or that of the headphones in use, as for a call: iOS takes out
/// echo and noise.
@MainActor
final class SystemMic: MicSource {
    enum Failure: Error { case noMicrophone }

    private var engine: AVAudioEngine?
    private var part: SoundSession.Part?
    private var watch: (any NSObjectProtocol)?
    private var take: (@Sendable ([Float]) -> Void)?
    private var told: @MainActor (SoundNews) -> Void = { _ in }
    private static let log = Logger(subsystem: "app.nectarlink", category: "sound")

    func start(take: @escaping @Sendable ([Float]) -> Void, told: @escaping @MainActor (SoundNews) -> Void) throws {
        self.take = take
        self.told = told
        part = try SoundSession.shared.begin(.talk) { [weak self] in self?.note($0) }
        do {
            try run()
        } catch {
            stop()
            throw error
        }
    }

    func goOn() -> Bool {
        do {
            try run()
            return true
        } catch {
            Self.log.error("the microphone doesn't go on: \((error as NSError).code, privacy: .public)")
            return false
        }
    }

    func stop() {
        halt()
        take = nil
        SoundSession.shared.end(part)
        part = nil
    }

    private func note(_ news: SoundNews) {
        switch news {
        case .interrupted: halt()
        case .over(goesOn: true), .reset: _ = goOn()
        case .over, .unplugged: break
        }
        told(news)
    }

    private func run() throws {
        halt()
        guard part != nil, let take else { return }
        let engine = AVAudioEngine()
        let input = engine.inputNode
        do {
            try input.setVoiceProcessingEnabled(true)
            // The PC's own sound may play here too, and stays as loud as it is.
            input.voiceProcessingOtherAudioDuckingConfiguration = .init(enableAdvancedDucking: false, duckingLevel: .min)
        } catch {
            // An odd headset can't. Its plain sound is still better than none.
            Self.log.notice("no echo cancellation on this microphone")
        }
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Failure.noMicrophone }
        let resampler = Resampler(from: format.sampleRate, take)
        let sink = Self.sink(resampler)
        engine.attach(sink)
        // Every ten milliseconds or so. A tap would give a tenth of a second at a time.
        engine.connect(input, to: sink, format: format)
        engine.prepare()
        try engine.start()
        self.engine = engine
        watch = NotificationCenter.default.addObserver(forName: .AVAudioEngineConfigurationChange, object: engine, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                // One that still runs has taken the change by itself.
                if self?.engine?.isRunning == false { _ = self?.goOn() }
            }
        }
    }

    private func halt() {
        if let watch { NotificationCenter.default.removeObserver(watch) }
        watch = nil
        engine?.stop()
        engine = nil
    }

    /// Made off the main actor: iOS calls it on the audio thread, which only copies.
    nonisolated private static func sink(_ resampler: Resampler) -> AVAudioSinkNode {
        AVAudioSinkNode { _, count, list in
            // The first channel: with echo cancellation the others are only for iOS.
            guard let data = list.pointee.mBuffers.mData else { return noErr }
            let samples = UnsafeBufferPointer(start: data.assumingMemoryBound(to: Float.self), count: Int(count))
            resampler.add(Array(samples))
            return noErr
        }
    }
}

/// Makes 48 kHz of whatever the microphone gives: a headset's may have a third of that.
private final class Resampler: Sendable {
    private let queue = DispatchQueue(label: "app.nectarlink.mic", qos: .userInteractive)
    private let take: @Sendable ([Float]) -> Void
    private let converter: AVAudioConverter?
    private let formats: (from: AVAudioFormat, to: AVAudioFormat)?

    init(from rate: Double, _ take: @escaping @Sendable ([Float]) -> Void) {
        self.take = take
        guard rate != Double(MicPackets.rate), let from = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 1),
              let to = AVAudioFormat(standardFormatWithSampleRate: Double(MicPackets.rate), channels: 1) else {
            (converter, formats) = (nil, nil)
            return
        }
        (converter, formats) = (AVAudioConverter(from: from, to: to), (from, to))
    }

    func add(_ samples: [Float]) {
        queue.async { [self] in take(converted(samples)) }
    }

    /// Only on `queue`.
    private func converted(_ samples: [Float]) -> [Float] {
        guard let converter, let formats, !samples.isEmpty else { return samples }
        let most = AVAudioFrameCount(Double(samples.count) * formats.to.sampleRate / formats.from.sampleRate + 32)
        guard let input = AVAudioPCMBuffer(pcmFormat: formats.from, frameCapacity: AVAudioFrameCount(samples.count)),
              let output = AVAudioPCMBuffer(pcmFormat: formats.to, frameCapacity: most) else { return [] }
        input.frameLength = AVAudioFrameCount(samples.count)
        samples.withUnsafeBufferPointer { from in
            guard let base = from.baseAddress else { return }
            input.floatChannelData?[0].update(from: base, count: samples.count)
        }
        nonisolated(unsafe) var waiting: AVAudioPCMBuffer? = input
        var error: NSError?
        converter.convert(to: output, error: &error) { _, status in
            defer { waiting = nil }
            status.pointee = waiting == nil ? .noDataNow : .haveData
            return waiting
        }
        guard error == nil, let made = output.floatChannelData?[0] else { return [] }
        return Array(UnsafeBufferPointer(start: made, count: Int(output.frameLength)))
    }
}
