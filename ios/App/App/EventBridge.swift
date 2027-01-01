// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Synchronization

/// Takes events from the core's thread to the main actor, in order.
///
/// The core waits for `onEvent` to return, so it only puts the event in a list. Whatever
/// gathers there before the main actor gets to it arrives as one batch. A transfer's
/// progress comes many times a second: only its newest one in a batch is kept.
final class EventBridge: EventListener {
    private struct State {
        var waiting: [Event] = []
        var draining = false
        var held = false
        var listeners: [UUID: AsyncStream<Event>.Continuation] = [:]
    }

    private let state = Mutex(State())
    private let deliver: @MainActor @Sendable ([Event]) -> Void

    init(deliver: @escaping @MainActor @Sendable ([Event]) -> Void) {
        self.deliver = deliver
    }

    /// A PC's picture and sound, dozens of times a second: they go straight to who shows and plays
    /// them, on the core's thread, never through the main actor. Without one they're dropped.
    private let stream = Mutex<(@Sendable (Event) -> Void)?>(nil)

    /// The PC's sound on its own, while this iPhone is its speaker. It goes on while a screen of the
    /// PC opens and closes, so it has a taker of its own, which comes first: nothing plays twice.
    private let speaker = Mutex<(@Sendable (Event) -> Void)?>(nil)

    func setStream(_ take: (@Sendable (Event) -> Void)?) {
        stream.withLock { $0 = take }
    }

    func setSpeaker(_ take: (@Sendable (Event) -> Void)?) {
        speaker.withLock { $0 = take }
    }

    private static func isStream(_ event: Event) -> Bool {
        switch event {
        case .pcMirrorConfig, .pcMirrorFrame, .pcMirrorEnded, .pcMirrorCaptureFailed, .pcMirrorRefused, .pcMirrorSecureScreen,
            .pcAudioFrame: true
        default: false
        }
    }

    func onEvent(event: Event) {
        if case .pcAudioFrame = event, let speaker = speaker.withLock({ $0 }) {
            speaker(event)
            return
        }
        if Self.isStream(event) {
            stream.withLock { $0 }?(event)
            return
        }
        let (listeners, start) = state.withLock { state in
            Self.add(event, to: &state.waiting)
            let start = !state.draining && !state.held
            if start { state.draining = true }
            return (Array(state.listeners.values), start)
        }
        for listener in listeners { listener.yield(event) }
        if start { drain() }
    }

    /// Keeps events back while the app reads the core's state, so an event that comes in
    /// between is folded into that state and not overwritten by it.
    func hold() {
        state.withLock { $0.held = true }
    }

    func release() {
        let start = state.withLock { state in
            state.held = false
            guard !state.waiting.isEmpty, !state.draining else { return false }
            state.draining = true
            return true
        }
        if start { drain() }
    }

    /// Every event from now on, for a feature that needs more than `AppModel` keeps.
    func events() -> AsyncStream<Event> {
        let id = UUID()
        let (stream, continuation) = AsyncStream.makeStream(of: Event.self)
        continuation.onTermination = { [weak self] _ in
            _ = self?.state.withLock { $0.listeners.removeValue(forKey: id) }
        }
        state.withLock { $0.listeners[id] = continuation }
        return stream
    }

    private func drain() {
        Task { @MainActor in
            while let batch = self.next() { self.deliver(batch) }
        }
    }

    private func next() -> [Event]? {
        state.withLock { state in
            guard !state.held, !state.waiting.isEmpty else {
                state.draining = false
                return nil
            }
            defer { state.waiting = [] }
            return state.waiting
        }
    }

    /// Adds `event`, dropping a waiting one that it makes pointless.
    static func add(_ event: Event, to waiting: inout [Event]) {
        if case .transfer(let new) = event {
            waiting.removeAll { old in
                guard case .transfer(let old) = old else { return false }
                return old.id == new.id && old.status == .running
            }
        }
        waiting.append(event)
    }
}
