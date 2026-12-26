// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import LocalAuthentication
import NectarlinkCore
import Observation
import Synchronization
import UIKit

/// What the owner is asked before a key is used.
struct UnlockQuestion: Identifiable, Equatable, Sendable {
    enum Kind: Equatable, Sendable {
        /// May this PC be unlocked with this iPhone from now on?
        case enroll
        case unlock
    }

    let id: UUID
    let kind: Kind
    let pc: String
    let pcName: String
    let accountName: String

    init(_ kind: Kind, pc: String, pcName: String, accountName: String) {
        id = UUID()
        self.kind = kind
        self.pc = pc
        self.pcName = pcName
        self.accountName = accountName
    }
}

/// A new Linux key's fingerprint, to compare with the PC's screen.
struct UnlockComparison: Identifiable, Equatable, Sendable {
    let id = UUID()
    let pcName: String
    let accountName: String
    let fingerprint: String
}

/// Asks the owner, one question at a time, then lets Face ID or Touch ID confirm.
@MainActor
@Observable
final class UnlockDesk {
    enum Answer: Sendable { case yes, no, closed }

    /// The question on screen.
    private(set) var question: UnlockQuestion?
    var comparison: UnlockComparison?
    /// Why a PC's key can't be used any more. Only the owner can have a new one made, and
    /// starts that on the PC.
    enum Loss: Equatable, Sendable {
        /// Face ID or Touch ID was set up anew, so iOS destroyed the key.
        case changed
        /// There's none here, or it doesn't open what the PC kept.
        case missing
    }

    /// Called with the PC's name when its key is gone.
    @ObservationIgnored var keyGone: (@MainActor (String, Loss) -> Void)?

    @ObservationIgnored private var waiting: [(question: UnlockQuestion, answer: CheckedContinuation<Answer, Never>)] = []
    @ObservationIgnored private var expected: [String: ContinuousClock.Instant] = [:]
    /// Tells the user when the app isn't on screen.
    @ObservationIgnored var notify: (@MainActor (UnlockQuestion) -> Void)?

    /// The user just tapped Unlock for this PC here, so its request needs no second question.
    func expect(_ pc: String) {
        expected[pc] = .now + .seconds(20)
    }

    /// The PC didn't take the tap: it stands for nothing any more.
    func expectNothing(_ pc: String) {
        expected[pc] = nil
    }

    func ask(_ question: UnlockQuestion) async -> Answer {
        if question.kind == .unlock, let until = expected.removeValue(forKey: question.pc), until > .now { return .yes }
        if UIApplication.shared.applicationState != .active { notify?(question) }
        return await withCheckedContinuation { continuation in
            waiting.append((question, continuation))
            showNext()
        }
    }

    func answer(_ id: UUID, _ answer: Answer) {
        guard let index = waiting.firstIndex(where: { $0.question.id == id }) else { return }
        waiting.remove(at: index).answer.resume(returning: answer)
        showNext()
    }

    private func showNext() {
        question = waiting.first?.question
    }
}

/// Gets the owner's yes for a request of the core's. The core calls on a thread of its own
/// and waits, so this blocks. Never call it on the main thread.
struct UnlockPrompter: Sendable {
    let desk: UnlockDesk
    /// Face ID, or a stand-in for tests.
    var evaluate: @Sendable (_ reason: String) async throws -> UnlockApproval = Self.biometrics

    /// `isCancelled` is asked while waiting: the PC may take its request back.
    func approve(_ question: UnlockQuestion, within limit: Duration, isCancelled: @Sendable () -> Bool = { false }) throws -> UnlockApproval {
        dispatchPrecondition(condition: .notOnQueue(.main))
        guard !isCancelled() else { throw UnlockRefusal.Declined }
        let outcome = Outcome()
        let task = Task {
            switch await desk.ask(question) {
            case .no: outcome.end(.failure(.Declined))
            case .closed: outcome.end(.failure(.Dismissed))
            case .yes:
                do {
                    outcome.end(.success(try await evaluate(Self.reason(question))))
                } catch {
                    outcome.end(.failure(Self.refusal(error)))
                }
            }
        }
        let clock = ContinuousClock()
        let deadline = clock.now + limit
        while !outcome.wait(.milliseconds(200)) {
            if isCancelled() || clock.now >= deadline { outcome.end(.failure(.Declined)) }
        }
        task.cancel()
        Task { @MainActor in desk.answer(question.id, .closed) }
        return try outcome.get()
    }

    /// The first ending counts.
    private final class Outcome: Sendable {
        private let ended = DispatchSemaphore(value: 0)
        private let result = Mutex<Result<UnlockApproval, UnlockRefusal>?>(nil)

        func end(_ new: Result<UnlockApproval, UnlockRefusal>) {
            result.withLock { if $0 == nil { $0 = new } }
            ended.signal()
        }

        func wait(_ time: DispatchTimeInterval) -> Bool {
            ended.wait(timeout: .now() + time) == .success
        }

        func get() throws -> UnlockApproval {
            guard let result = result.withLock({ $0 }) else { throw UnlockRefusal.Declined }
            return try result.get()
        }
    }

    static func reason(_ question: UnlockQuestion) -> String {
        switch question.kind {
        case .enroll:
            String(localized: "unlock.reason_enroll", defaultValue: "Let \(question.pcName) unlock with this iPhone.")
        case .unlock:
            String(localized: "unlock.reason_unlock", defaultValue: "Unlock \(question.pcName).")
        }
    }

    @Sendable
    static func biometrics(_ reason: String) async throws -> UnlockApproval {
        let approval = UnlockApproval(context: LAContext())
        // No "Enter Password": the iPhone's code isn't enough to open a PC.
        approval.context.localizedFallbackTitle = ""
        return try await withTaskCancellationHandler {
            try await approval.context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason)
            return approval
        } onCancel: {
            approval.context.invalidate()
        }
    }

    /// Only the owner's no may count as one: five make the PC stop asking for a while.
    static func refusal(_ error: any Error) -> UnlockRefusal {
        if let refusal = error as? UnlockRefusal { return refusal }
        guard let error = error as? LAError else { return .Dismissed }
        return switch error.code {
        case .userCancel, .userFallback, .authenticationFailed, .biometryLockout: .Declined
        case .biometryNotAvailable, .biometryNotEnrolled, .passcodeNotSet: .Unsupported
        default: .Dismissed
        }
    }
}
