// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation
import os

/// A PC wakes this app over Bluetooth when something waits (docs/protocol/doorbell.md). Off
/// until the user sets it up, for one PC at a time.
///
/// A ring says "connect to me" and nothing else. The app then visits that PC over the network,
/// takes what's small and tells the user of the rest. All of it in the few seconds iOS gives.
@MainActor
@Observable
final class Doorbell {
    enum State: Equatable, Sendable { case off, settingUp, on }

    /// What it needs of the app, and tests replace.
    struct Surroundings {
        /// Asks a connected PC for a key.
        var askForKey: @MainActor (String) async throws -> Data
        /// Tells the PC that it's over, now or when it's next there.
        var end: @MainActor (String) async -> Void
        var visit: @MainActor (String) async throws -> Visit
        /// Shows a notification: its ID, the PC's name, the text.
        var notify: @MainActor (_ id: String, _ pcName: String, _ text: String) -> Void
        var isOnScreen: @MainActor () -> Bool
        var now: () -> UInt64 = { UInt64(max(0, Date.now.timeIntervalSince1970 * 1000)) }
        /// How long the PC the user chose has to prove that it's the right one. The user may
        /// have to compare a number on both first.
        var answers = Duration.seconds(60)
        /// When it took the hello and no ring came, the next hello goes out after this.
        var again = Duration.seconds(5)
    }

    private(set) var states: [String: State] = [:]
    @ObservationIgnored var surroundings: Surroundings?

    @ObservationIgnored private let records: DoorbellRecords
    @ObservationIgnored private let radio: any DoorbellRadio
    /// Whoever waits for the chosen PC to prove itself.
    @ObservationIgnored private var proof: Proof?
    @ObservationIgnored private var visiting: Set<String> = []
    @ObservationIgnored private var isActive = false
    private static let log = Logger(subsystem: "app.nectarlink", category: "doorbell")

    /// Any device nearby can look like the PC and take a hello. Only the PC has the key, so
    /// only its ring says that it's the one.
    private struct Proof {
        let radio: UUID
        let done: CheckedContinuation<Bool, Never>
        var tookHello = false
        var rang = false
        /// Hellos it took without a ring after them.
        var unanswered = 0
    }

    /// So many hellos without a ring, and it's another device.
    private static let hellos = 3

    init(records: DoorbellRecords, radio: any DoorbellRadio) {
        self.records = records
        self.radio = radio
        radio.heard = { [weak self] in self?.hear($0) }
    }

    /// Before the app finished launching: iOS may have started it for a ring. While the list
    /// can't be read nobody knows of a doorbell, so it's tried again: when iOS says that the
    /// app's files can be read, and when the app comes on screen.
    func activate() {
        guard !isActive, records.isReadable else { return }
        isActive = true
        records.sweep()
        for record in records.all { states[record.pc] = .on }
        guard !records.all.isEmpty else { return }
        radio.start()
        for record in records.all { radio.connect(record.radio) }
    }

    func state(_ pc: String) -> State { states[pc] ?? .off }

    // MARK: Setting it up

    func setUp(_ pc: String, name: String) async throws(DoorbellTrouble) {
        guard let surroundings, state(pc) == .off, !states.values.contains(.settingUp) else { return }
        activate()
        // There may be one already.
        guard isActive else { throw .notKept }
        guard state(pc) == .off else { return }
        states[pc] = .settingUp
        let key: Data
        do {
            // From here on the PC can be found over Bluetooth for three minutes.
            key = try await surroundings.askForKey(pc)
        } catch NectarlinkError.Denied {
            states[pc] = nil
            throw .bluetoothOff
        } catch {
            states[pc] = nil
            throw .refused
        }
        do {
            try await makeUp(pc, name, key, surroundings)
            states[pc] = .on
        } catch {
            forgetHere(pc)
            // The PC still waits to be found, or has taken the key already. Not a new try
            // before it was told, or it would end that one.
            states[pc] = .settingUp
            await surroundings.end(pc)
            states[pc] = nil
            throw error
        }
    }

    private func makeUp(_ pc: String, _ name: String, _ key: Data, _ surroundings: Surroundings) async throws(DoorbellTrouble) {
        radio.start()
        let chosen = try await radio.choose(pcName: name)
        do {
            try records.keep(.init(pc: pc, radio: chosen, pcName: name), key: key)
        } catch {
            radio.forget(chosen)
            throw .notKept
        }
        // Ended below, or it would answer for a later try.
        let patience = Task { await wait(for: chosen, surroundings) }
        let proven = await withCheckedContinuation { done in
            proof = Proof(radio: chosen, done: done)
            radio.connect(chosen)
        }
        patience.cancel()
        // Turned off or unpaired while iOS was asking.
        guard records.of(pc) != nil else { throw .cancelled }
        // Someone else's PC, or one that's gone again.
        guard proven else { throw .notFound }
    }

    /// Says hello again while no ring comes, and gives up in the end.
    private func wait(for chosen: UUID, _ surroundings: Surroundings) async {
        let end = ContinuousClock.now + surroundings.answers
        while ContinuousClock.now < end {
            guard (try? await Task.sleep(for: min(surroundings.again, end - ContinuousClock.now))) != nil else { return }
            guard var now = proof, now.radio == chosen, now.tookHello else { continue }
            now.unanswered += 1
            proof = now
            guard now.unanswered < Self.hellos else { break }
            sayHello(to: chosen)
        }
        settle(chosen, false)
    }

    private func settle(_ radio: UUID, _ proven: Bool) {
        guard let waits = proof, waits.radio == radio else { return }
        proof = nil
        waits.done.resume(returning: proven)
    }

    /// The ring can come before iOS says that the hello was taken.
    private func note(_ radio: UUID, _ change: (inout Proof) -> Void) {
        guard var now = proof, now.radio == radio else { return }
        change(&now)
        proof = now
        if now.tookHello, now.rang { settle(radio, true) }
    }

    /// Ends it on both sides.
    func turnOff(_ pc: String) async {
        forgetHere(pc)
        await surroundings?.end(pc)
    }

    /// The PC ended it, or isn't paired any more.
    func ended(_ pc: String) {
        // The core says so too when this side ended it to make a new one.
        guard state(pc) != .settingUp || records.of(pc) != nil else { return }
        forgetHere(pc)
    }

    private func forgetHere(_ pc: String) {
        let record = records.of(pc)
        records.forget(pc)
        states[pc] = nil
        guard let record else { return }
        radio.forget(record.radio)
        settle(record.radio, false)
    }

    /// The app is on screen: what waits is shown there, and may be told again later.
    func appeared() {
        activate()
        for record in records.all where record.told != nil { _ = records.change(record.pc) { $0.told = nil } }
    }

    // MARK: Ringing

    private func hear(_ signal: DoorbellSignal) {
        switch signal {
        case .ready(let radio): sayHello(to: radio)
        case .ring(let radio, let ring): rang(radio, ring)
        case .takenAway(let radio):
            guard let pc = records.of(radio: radio)?.pc else { return }
            Task { await turnOff(pc) }
        }
    }

    /// After every connection: it's how the PC knows which iPhone this is.
    private func sayHello(to radio: UUID) {
        guard let record = records.of(radio: radio), let key = records.key(record.pc), let surroundings else { return }
        let counter = max(surroundings.now(), record.hello + 1)
        guard records.change(record.pc, { $0.hello = counter }), let hello = doorbellHello(key: key, counter: counter) else { return }
        Task {
            let known = await self.radio.say(hello, to: radio)
            if known {
                note(radio) { $0.tookHello = true }
            } else {
                Self.log.notice("the PC at the doorbell doesn't know this iPhone")
                settle(radio, false)
            }
        }
    }

    private func rang(_ radio: UUID, _ ring: Data) {
        // Anyone could make noise here: only a ring of that PC's that never came before counts.
        guard let record = records.of(radio: radio), let key = records.key(record.pc),
              let counter = doorbellCheckRing(key: key, last: record.ring, ring: ring),
              records.change(record.pc, { $0.ring = counter }) else { return }
        // While it's set up a ring only says that this is the PC.
        guard state(record.pc) == .on else { return note(radio) { $0.rang = true } }
        Task { await visit(record.pc) }
    }

    /// Takes what waits on `pc`, and tells the user of what's left.
    func visit(_ pc: String) async {
        guard let surroundings, visiting.insert(pc).inserted else { return }
        defer { visiting.remove(pc) }
        do {
            let visit = try await surroundings.visit(pc)
            tell(pc, visit, surroundings)
        } catch NectarlinkError.Declined {
            // The app is open: the PC is connected already, or about to be.
        } catch {
            Self.log.notice("the PC rang and couldn't be reached: \(String(describing: error), privacy: .private)")
            guard !surroundings.isOnScreen(), let name = records.of(pc)?.pcName else { return }
            tellOnce(pc, "unreached", String(localized: "doorbell.unreached", defaultValue: "\(name) has something for this iPhone. Open NectarLink to get it."), surroundings)
        }
    }

    private func tell(_ pc: String, _ visit: Visit, _ surroundings: Surroundings) {
        guard !surroundings.isOnScreen(), let name = records.of(pc)?.pcName else { return }
        if visit.ring {
            surroundings.notify("doorbell:ring:\(pc)", name, String(localized: "doorbell.found", defaultValue: "\(name) is looking for this iPhone."))
        }
        if visit.unlock {
            surroundings.notify("unlock:\(pc)", name, String(localized: "unlock.notification", defaultValue: "Open NectarLink to unlock \(name)."))
        }
        if visit.files > 0 {
            let text = Self.waiting(visit, on: name)
            tellOnce(pc, text, text, surroundings)
        }
    }

    /// The PC rings again every hour for what waits. The user hears of the same only once
    /// until the app was open.
    private func tellOnce(_ pc: String, _ what: String, _ text: String, _ surroundings: Surroundings) {
        guard let record = records.of(pc), record.told != what, records.change(pc, { $0.told = what }) else { return }
        surroundings.notify("doorbell:waiting:\(pc)", record.pcName, text)
    }

    static func waiting(_ visit: Visit, on pc: String) -> String {
        let size = Int64(clamping: visit.bytes).formatted(.byteCount(style: .file))
        if visit.files == 1, let name = visit.names.first {
            return String(localized: "doorbell.one_waits", defaultValue: "\(pc) wants to send \(name) (\(size)). Open NectarLink to get it.")
        }
        return String(localized: "doorbell.files_wait", defaultValue: "\(pc) wants to send \(Int(visit.files)) files (\(size)). Open NectarLink to get them.")
    }
}
