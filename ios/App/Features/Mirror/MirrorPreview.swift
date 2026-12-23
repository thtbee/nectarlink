// SPDX-License-Identifier: GPL-3.0-or-later
#if DEBUG
import Foundation
import NectarlinkCore

/// Made-up states of "Show my screen" for previews and UI tests, asked for with
/// `-nl-mirror <state>` next to `-nl-ui-test connected`. The app you install has none of it.
@MainActor
enum MirrorPreview {
    enum State: String {
        /// The page before anything was asked. "Choose what to share" then goes through.
        case ready
        /// A PC asked.
        case asked
        case showing
        case unavailable
    }

    static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-mirror"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    /// Always lets the user share, and never sends a picture.
    private final class Screen: ScreenSource {
        let isAvailable: Bool
        init(isAvailable: Bool) { self.isAvailable = isAvailable }
        func choose() async throws -> Bool { true }
        func start(_ request: MirrorRequest, into pipeline: MirrorPipeline, ended: @escaping @MainActor (ScreenEnd) -> Void) async throws {}
        func stop() async {}
    }

    private final class Stream: MirrorStream, @unchecked Sendable {
        convenience init() { self.init(noHandle: .init()) }
        override func send(kind: VideoPacketKind, timeUs: UInt64, data: Data) -> MirrorSendResult { .queued }
        override func end() {}
        override func endBecause(reason: MirrorEndReason) {}
    }

    /// A PC that takes the picture as soon as it's told about it.
    private final class Node: NectarlinkNode, @unchecked Sendable {
        convenience init() { self.init(noHandle: .init()) }
        override func peerOffers(id: String, capability: String) throws -> Bool { true }
        override func askPcToShowScreen(id: String) async throws {
            await MainActor.run { MirrorCenter.shared.requested(MirrorRequest(pc: id)) }
        }
        override func mirrorOpen(pcId: String) async throws -> MirrorStream { Stream() }
        override func mirrorStop(pcId: String, session: UInt32) async throws {}
    }

    static func center() -> MirrorCenter? {
        requested().map { MirrorCenter(source: Screen(isAvailable: $0 != .unavailable), isOnScreen: { true }) }
    }

    static func prepare(_ model: AppModel, _ router: Router) {
        guard let state = requested(), let pc = model.pc else { return }
        model.setPreviewNode(Node())
        let center = MirrorCenter.shared
        center.attach(model, openScreen: { _ in }, notify: { _, _, _ in }, workEnded: {})
        router.sheet = .showScreen(pc.id)
        switch state {
        case .ready, .unavailable: break
        case .asked: center.requested(MirrorRequest(pc: pc.id))
        case .showing: Task { await center.show(on: pc.id) }
        }
    }
}
#endif
