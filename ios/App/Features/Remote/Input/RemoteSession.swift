// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore
import Observation
import Synchronization

/// Whether a PC takes input from this phone.
enum RemoteAccess: Equatable, Sendable {
    /// Not known yet: shown as if allowed, so nothing flickers on a quick answer.
    case checking
    case allowed
    /// Off for this phone on the PC, which is asking its user now.
    case denied
    /// NectarLink on the PC is too old for it.
    case unsupported
    case offline

    init(_ error: any Error) {
        self = switch error {
        case NectarlinkError.Denied: .denied
        case NectarlinkError.Unsupported: .unsupported
        default: .offline
        }
    }
}

/// This phone as one PC's touchpad, keyboard and slide remote.
@MainActor
@Observable
final class RemoteSession {
    let pcID: String
    private(set) var access = RemoteAccess.checking
    /// Goes up when typed text didn't arrive: what the field shows is no longer what the PC has.
    private(set) var typingLost = 0
    /// The PC offers its magnifier but said it can't zoom now.
    private(set) var cannotZoom = false

    @ObservationIgnored private let node: NectarlinkNode
    @ObservationIgnored private var queue: RemoteQueue!

    init(pcID: String, node: NectarlinkNode) {
        self.pcID = pcID
        self.node = node
        let drops = InputDrops(pcID: pcID)
        queue = RemoteQueue(
            reason: { Self.word(for: $0) },
            report: { [weak self] outcome in
                switch outcome {
                case let .sent(input):
                    // Movement comes many times a second and says nothing new.
                    guard !input.isUnanswered else { return }
                    Task { @MainActor [weak self] in self?.answered(.allowed) }
                case let .late(input):
                    drops.note("late")
                    if input.isTyping { Task { @MainActor [weak self] in self?.typingLost += 1 } }
                case let .failed(input, reason):
                    drops.note(reason)
                    Task { @MainActor [weak self] in
                        if input.isTyping { self?.typingLost += 1 }
                        if case .magnify = input, reason == "unsupported" {
                            self?.cannotZoom = true
                        } else if !input.isUpdate {
                            self?.answered(Self.access(for: reason))
                        }
                    }
                }
            },
            send: { try await node.send($0, to: pcID) }
        )
    }

    func send(_ input: RemoteInput) { queue.add(input) }
    func send(_ inputs: [RemoteInput]) { queue.add(inputs) }

    /// Types a sentence that was dictated.
    func say(_ text: String) {
        queue.add(RemoteText.inputs(for: text).map { if case let .text(piece) = $0 { .said(piece) } else { $0 } })
    }

    /// Asks the PC whether it takes input from this phone, and again every moment while it
    /// doesn't, so the notice goes as soon as someone allows it there. Runs while the screen shows.
    func watchAccess() async {
        while !Task.isCancelled {
            if access != .allowed, access != .unsupported { await ask() }
            guard (try? await Task.sleep(for: .milliseconds(access == .allowed ? 500 : 1500))) != nil else { return }
        }
    }

    private func ask() async {
        do {
            try await node.remoteCheck(id: pcID)
            access = .allowed
        } catch {
            if !Task.isCancelled { access = RemoteAccess(error) }
        }
    }

    /// The PC refused something that goes another way (a Deck tile).
    func refused(_ next: RemoteAccess) { answered(next) }

    private func answered(_ next: RemoteAccess) {
        if access != next { access = next }
    }

    /// Fixed words, never text from the PC or the user: they go into the activity log.
    nonisolated private static func word(for error: any Error) -> String {
        switch error {
        case NectarlinkError.Denied: "denied"
        case NectarlinkError.Unsupported: "unsupported"
        case NectarlinkError.Offline: "pc_offline"
        case NectarlinkError.NotPaired: "not_paired"
        case NectarlinkError.Timeout: "timeout"
        case NectarlinkError.Network: "network"
        case is NectarlinkError: "error"
        default: "app_error"
        }
    }

    nonisolated private static func access(for word: String) -> RemoteAccess {
        switch word {
        case "denied": .denied
        case "unsupported": .unsupported
        default: .offline
        }
    }
}

/// Input for a PC that this phone didn't send, and why, in the activity log a problem report
/// carries.
private final class InputDrops: Sendable {
    private let pcID: String
    private let limiter = Mutex(InputDropLimiter())

    init(pcID: String) { self.pcID = pcID }

    func note(_ reason: String) {
        let now = ProcessInfo.processInfo.systemUptime
        guard let count = limiter.withLock({ $0.note(reason, at: now) }) else { return }
        logInputNotSent(pcId: pcID, kind: "control", reason: reason, count: count)
    }
}

extension NectarlinkNode {
    /// Sends one input and waits for the PC's answer; movement goes without one.
    func send(_ input: RemoteInput, to pc: String) async throws {
        switch input {
        case let .move(dx, dy):
            try await remoteMove(id: pc, dx: Self.within(dx, 4000), dy: Self.within(dy, 4000))
        case let .scroll(dx, dy):
            try await remoteScroll(id: pc, dx: Self.within(dx, 200), dy: Self.within(dy, 200), fast: true)
        case let .laser(x, y):
            try await remoteLaser(id: pc, on: true, x: Float(x), y: Float(y))
        case .laserOff:
            try await remoteLaser(id: pc, on: false, x: 0.5, y: 0.5)
        case let .button(button, action):
            try await remoteButton(id: pc, button: button.rawValue, action: action.rawValue)
        case let .gesture(gesture):
            try await remoteGesture(id: pc, gesture: gesture.rawValue)
        case let .text(text), let .said(text):
            try await remoteText(id: pc, text: text)
        case let .key(key, mods):
            try await remoteKey(id: pc, key: key, mods: mods.map(\.rawValue))
        case let .slide(command):
            try await remoteSlide(id: pc, action: command.rawValue)
        case let .magnify(step):
            try await remoteMagnify(id: pc, action: step.rawValue)
        case let .pad(pad, _):
            try await send(pad, to: pc, reliable: false)
        case .padOff:
            try await remotePadOff(id: pc)
        case let .touch(step, place):
            let action: TouchPhase = switch step {
            case .down: .down
            case .move: .move
            case .up: .up
            }
            try await sendPcMirrorInput(pcId: pc, input: .touch(action: action, x: Float(place.x), y: Float(place.y)))
        case let .scrollAt(place, dx, dy):
            try await sendPcMirrorInput(pcId: pc, input: .scroll(x: Float(place.x), y: Float(place.y), dx: Float(dx), dy: Float(dy)))
        case let .screenKey(key):
            try await sendPcMirrorInput(pcId: pc, input: .key(key: key))
        }
    }

    /// `reliable` plugs the controller in and tells whether the PC could.
    func send(_ pad: PadState, to pc: String, reliable: Bool) async throws {
        try await remotePad(
            id: pc, buttons: pad.buttons.rawValue, lt: pad.leftTrigger, rt: pad.rightTrigger, lx: pad.left.x, ly: pad.left.y,
            rx: pad.right.x, ry: pad.right.y, reliable: reliable
        )
    }

    /// The protocol refuses a step beyond `limit` (`docs/protocol/remote.md` §3).
    private static func within(_ value: Double, _ limit: Double) -> Float {
        value.isFinite ? Float(min(max(value, -limit), limit)) : 0
    }
}
