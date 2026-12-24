// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation
import NectarlinkShared
import Observation
import UserNotifications

/// The share sheet, step by step: which PC, copying into the outbox, a knock at the app,
/// and what the user has to know or do next.
@MainActor
@Observable
final class ShareModel {
    enum Phase: Equatable, Sendable {
        case choosing
        /// Copying: how many of the shared things are done.
        case copying(Int)
        /// The app has it and is sending.
        case sending
        case sent
        /// The PC isn't there. The app sends it later.
        case waiting(String)
        /// The app isn't running. A notification is on screen to open it with.
        case tapNotification
        /// The same, without permission for notifications.
        case openApp
        case failed(String)
    }

    private(set) var phase: Phase = .choosing
    let snapshot: Snapshot?
    var chosen: String?
    /// Things that couldn't be read and stay behind.
    private(set) var skipped = 0

    var count: Int { providers.count }
    var pcs: [Snapshot.PC] { snapshot?.pcs ?? [] }
    var pc: Snapshot.PC? { pcs.first { $0.id == chosen } }

    /// How long the app gets to answer the knock, and then to be done while the sheet waits.
    static let answerTime = Duration.seconds(2)
    static let sendTime = Duration.seconds(6)

    @ObservationIgnored private let providers: [NSItemProvider]
    @ObservationIgnored private let outbox: Outbox?
    @ObservationIgnored private let close: @MainActor () -> Void
    @ObservationIgnored private var work: Task<Void, Never>?
    /// Copied, and the app hasn't answered yet: until then Cancel still takes it back.
    @ObservationIgnored private var unanswered: UUID?

    init(
        providers: [NSItemProvider], snapshot: Snapshot? = .read(), outbox: Outbox? = AppGroup.container.map(Outbox.init(group:)),
        close: @escaping @MainActor () -> Void
    ) {
        self.providers = providers
        self.snapshot = snapshot
        self.outbox = outbox
        self.close = close
        chosen = snapshot?.selectedPC?.id
    }

    func send() {
        guard phase == .choosing, let pc, let outbox else {
            if outbox == nil { phase = .failed(Self.unreadable) }
            return
        }
        phase = .copying(0)
        work = Task {
            do {
                let id = try await copy(to: outbox, for: pc)
                await handOver(id, outbox, to: pc)
            } catch is CancellationError {
                finish()
            } catch OutboxError.noSpace {
                phase = .failed(String(localized: "share.no_space", defaultValue: "Not enough space on this iPhone."))
            } catch {
                phase = .failed(Self.unreadable)
            }
        }
    }

    func finish() {
        work?.cancel()
        if let unanswered { outbox?.discard(unanswered) }
        unanswered = nil
        close()
    }

    /// The sheet is gone. What's half copied goes too; what's in the outbox stays.
    func gone() {
        work?.cancel()
    }

    private static var unreadable: String {
        String(localized: "share.unreadable", defaultValue: "This can't be sent from here.")
    }

    private func copy(to outbox: Outbox, for pc: Snapshot.PC) async throws -> UUID {
        var draft = try outbox.begin(pc: pc.id, source: .share)
        do {
            for (number, provider) in providers.enumerated() {
                try Task.checkCancellation()
                phase = .copying(number)
                do {
                    try await SharedItems.add(provider, to: &draft)
                } catch OutboxError.noSpace {
                    throw OutboxError.noSpace
                } catch is CancellationError {
                    throw CancellationError()
                } catch {
                    try Task.checkCancellation()
                    skipped += 1
                }
            }
            try draft.commit()
        } catch {
            draft.discard()
            throw error
        }
        return draft.id
    }

    private func handOver(_ id: UUID, _ outbox: Outbox, to pc: Snapshot.PC) async {
        phase = .copying(count)
        unanswered = id
        #if DEBUG
        Self.noteMemory()
        #endif
        DarwinSignal.outbox.post()
        let first = await answer(id, outbox, within: Self.answerTime, until: { _ in true })
        guard unanswered != nil else { return }
        unanswered = nil
        guard let first else {
            // Nobody's home: iOS lets no share sheet open its app, but a notification may. iOS can
            // take its time with that, and what to do is true without it too.
            phase = .openApp
            if await notify(id, pc) { phase = .tapNotification }
            return
        }
        phase = .sending
        let last = await answer(id, outbox, within: Self.sendTime) { $0.state != .taken } ?? first
        phase = switch last.state {
        case .taken: .sending
        case .sent: .sent
        case .waiting: .waiting(last.pcName ?? pc.name)
        case .failed: .failed(last.reason ?? Self.unreadable)
        }
    }

    /// What the app says about the item, once `isEnough` likes it.
    private func answer(
        _ id: UUID, _ outbox: Outbox, within limit: Duration, until isEnough: @Sendable (OutboxState) -> Bool
    ) async -> OutboxState? {
        let clock = ContinuousClock()
        let end = clock.now + limit
        while clock.now < end, !Task.isCancelled {
            if let state = outbox.state(of: id), isEnough(state) { return state }
            try? await Task.sleep(for: .milliseconds(100))
        }
        return nil
    }

    #if DEBUG
    private static func noteMemory() {
        var info = task_vm_info_data_t()
        var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
        let result = withUnsafeMutablePointer(to: &info) { pointer in
            pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
            }
        }
        guard result == KERN_SUCCESS, let group = AppGroup.container else { return }
        try? Data(String(info.ledger_phys_footprint_peak).utf8).write(to: group.appending(path: ShareNotice.memoryFile))
    }
    #endif

    private func notify(_ id: UUID, _ pc: Snapshot.PC) async -> Bool {
        let center = UNUserNotificationCenter.current()
        switch await center.notificationSettings().authorizationStatus {
        case .authorized, .provisional, .ephemeral: break
        default: return false
        }
        let content = UNMutableNotificationContent()
        content.title = "NectarLink"
        content.body = String(localized: "share.tap_to_send", defaultValue: "Tap to send \(count) items to \(pc.name).", comment: "1 or more")
        content.sound = .default
        content.userInfo = [ShareNotice.placeKey: ShareNotice.outboxPlace]
        do {
            try await center.add(UNNotificationRequest(identifier: ShareNotice.identifier(id), content: content, trigger: nil))
            return true
        } catch {
            return false
        }
    }
}
