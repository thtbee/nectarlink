// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import AVFoundation
import CoreMedia
import Foundation
import NectarlinkCore
import Synchronization

/// A PC's pictures on their way to the screen. They come on the core's thread and go straight to
/// the layer's decoder from there: the main thread never sees them, so a busy screen doesn't
/// hold them up.
final class ScreenVideo: Sendable {
    /// What the one who shows them wants to know.
    enum News: Equatable, Sendable {
        case format(width: Int, height: Int, display: UInt32?)
        /// The first picture of what was asked for last is on the screen.
        case shows
        case needsWholePicture
        case ended
        case failed
        /// The PC's user said no, or nobody answered.
        case declined
        /// Windows covers its screen: a question of its own, or the lock screen.
        case covered(isLocked: Bool)
        case uncovered
    }

    /// Apple's renderer takes pictures on any thread; only its type doesn't say so.
    struct Screen: @unchecked Sendable {
        let renderer: AVSampleBufferVideoRenderer
    }

    private struct State {
        var screen: Screen?
        var gate = VideoGate()
        var codec = VideoCodec.h264
        var size = CGSize.zero
        var display: UInt32?
        var format: CMVideoFormatDescription?
        var hasShown = false
        /// The format of what's shown was told.
        var hasTold = false
        /// Whatever still comes is thrown away, until something is asked for again.
        var isPaused = false
    }

    private let pc: String
    private let state = Mutex(State())
    private let tell: @MainActor @Sendable (News) -> Void
    private let now: @Sendable () -> TimeInterval

    init(
        pc: String, now: @escaping @Sendable () -> TimeInterval = { ProcessInfo.processInfo.systemUptime },
        tell: @escaping @MainActor @Sendable (News) -> Void
    ) {
        self.pc = pc
        self.now = now
        self.tell = tell
    }

    /// Where the pictures go, or nil when the view is gone.
    func show(on screen: Screen?) {
        state.withLock { state in
            state.screen = screen
            state.gate.restart()
            state.hasShown = false
        }
    }

    /// The PC is about to be asked for a stream: what it sent before no longer counts.
    func begin(_ display: UInt32?) {
        let time = now()
        state.withLock { state in
            state.gate.begin(display, at: time)
            state.hasShown = false
            state.isPaused = false
        }
    }

    /// Nothing more of the PC is shown, not even what's on its way.
    func pause() { state.withLock { $0.isPaused = true } }

    var isPaused: Bool { state.withLock { $0.isPaused } }

    /// Called by the core, in the order the PC sent them.
    func take(_ event: Event) {
        switch event {
        case let .pcMirrorConfig(id, codec, width, height, display) where id == pc:
            let time = now()
            let news: News? = state.withLock { state in
                state.codec = VideoCodec(rawValue: codec) ?? .h264
                state.size = CGSize(width: Double(width), height: Double(height))
                state.format = nil
                state.gate.format(display)
                state.display = display
                state.hasTold = state.gate.isCurrent(at: time)
                return state.hasTold ? Self.format(of: state) : nil
            }
            if let news { say(news) }
        case let .pcMirrorFrame(id, isWhole, _, data) where id == pc:
            take(data, isWhole: isWhole)
        case let .pcMirrorEnded(id) where id == pc: say(.ended)
        case let .pcMirrorCaptureFailed(id) where id == pc: say(.failed)
        case let .pcMirrorRefused(id) where id == pc: say(.declined)
        case let .pcMirrorSecureScreen(id, isOn, isLocked) where id == pc: say(isOn ? .covered(isLocked: isLocked) : .uncovered)
        default: break
        }
    }

    private func take(_ data: Data, isWhole: Bool) {
        let time = now()
        let news: [News] = state.withLock { state in
            if state.isPaused { return [] }
            if let renderer = state.screen?.renderer, renderer.status == .failed || renderer.requiresFlushToResumeDecoding {
                renderer.flush()
                if !isWhole { state.gate.lost() }
                guard isWhole else { return [.needsWholePicture] }
            }
            switch state.gate.admit(isWhole: isWhole, at: time) {
            case .drop: return []
            case .dropAndAsk: return [.needsWholePicture]
            case .show: break
            }
            guard let renderer = state.screen?.renderer else { return [] }
            guard let sample = Self.sample(data, isWhole: isWhole, codec: state.codec, format: &state.format) else {
                state.gate.lost()
                return [.needsWholePicture]
            }
            renderer.enqueue(sample)
            var news: [News] = []
            if !state.hasTold { news.append(Self.format(of: state)) }
            if !state.hasShown { news.append(.shows) }
            (state.hasTold, state.hasShown) = (true, true)
            return news
        }
        for one in news { say(one) }
    }

    private static func format(of state: State) -> News {
        .format(width: Int(state.size.width), height: Int(state.size.height), display: state.display)
    }

    private func say(_ news: News) {
        // Through the main queue and not a task each: these must stay in order.
        let tell = tell
        DispatchQueue.main.async { MainActor.assumeIsolated { tell(news) } }
    }

    // MARK: For iOS's decoder

    /// The PC's picture as iOS takes it. A whole one brings the parameters `format` is made of.
    static func sample(_ data: Data, isWhole: Bool, codec: VideoCodec, format: inout CMVideoFormatDescription?) -> CMSampleBuffer? {
        data.withUnsafeBytes { bytes -> CMSampleBuffer? in
            let units = VideoUnits(bytes, codec: codec)
            if !units.parameters.isEmpty, let made = description(of: units, bytes, codec) {
                if format.map({ !CMFormatDescriptionEqual($0, otherFormatDescription: made) }) ?? true { format = made }
            }
            guard let format, units.length > 0, let block = block(of: units, bytes) else { return nil }
            var sample: CMSampleBuffer?
            var length = units.length
            var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()), decodeTimeStamp: .invalid)
            guard CMSampleBufferCreateReady(
                allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 1, sampleTimingArray: &timing,
                sampleSizeEntryCount: 1, sampleSizeArray: &length, sampleBufferOut: &sample
            ) == noErr, let sample else { return nil }
            // Shown as soon as it's decoded: what counts here is how late it is, not an even pace.
            if let all = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: true) as? [NSMutableDictionary], let first = all.first {
                first[kCMSampleAttachmentKey_DisplayImmediately as NSString] = true
                if !isWhole { first[kCMSampleAttachmentKey_NotSync as NSString] = true }
            }
            return sample
        }
    }

    private static func block(of units: VideoUnits, _ bytes: UnsafeRawBufferPointer) -> CMBlockBuffer? {
        var block: CMBlockBuffer?
        let length = units.length
        guard CMBlockBufferCreateWithMemoryBlock(
            allocator: nil, memoryBlock: nil, blockLength: length, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: length,
            flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block
        ) == noErr, let block else { return nil }
        var place: UnsafeMutablePointer<CChar>?
        guard CMBlockBufferGetDataPointer(block, atOffset: 0, lengthAtOffsetOut: nil, totalLengthOut: nil, dataPointerOut: &place) == noErr, let place else { return nil }
        units.write(from: bytes, into: UnsafeMutableRawBufferPointer(start: place, count: length))
        return block
    }

    private static func description(of units: VideoUnits, _ bytes: UnsafeRawBufferPointer, _ codec: VideoCodec) -> CMVideoFormatDescription? {
        guard let base = bytes.bindMemory(to: UInt8.self).baseAddress else { return nil }
        let places = units.parameters.map { base + $0.lowerBound }
        let sizes = units.parameters.map(\.count)
        var format: CMFormatDescription?
        let status = switch codec {
        case .h264:
            CMVideoFormatDescriptionCreateFromH264ParameterSets(
                allocator: nil, parameterSetCount: places.count, parameterSetPointers: places, parameterSetSizes: sizes, nalUnitHeaderLength: 4,
                formatDescriptionOut: &format
            )
        case .h265:
            CMVideoFormatDescriptionCreateFromHEVCParameterSets(
                allocator: nil, parameterSetCount: places.count, parameterSetPointers: places, parameterSetSizes: sizes, nalUnitHeaderLength: 4,
                extensions: nil, formatDescriptionOut: &format
            )
        }
        return status == noErr ? format : nil
    }
}
