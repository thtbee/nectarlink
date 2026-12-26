// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore
import Observation

/// Pairing with a PC, from the first look to the end: by its code, from the list of PCs
/// nearby, or with a link opened from outside the app.
@MainActor
@Observable
final class PairingFlow {
    /// A six-digit code that both screens show.
    struct Comparison: Equatable, Sendable {
        let peer: String
        let code: String
        let name: String
        /// "Windows", "Linux", "macOS".
        let system: String
    }

    enum Step: Equatable, Sendable {
        /// The camera and the list are open.
        case looking
        /// `name` is what the PC is called, when that's known.
        case connecting(name: String?)
        case comparing(Comparison)
        /// The user said the codes match. Waiting for the PC's user.
        case confirming(Comparison)
        case paired(id: String, name: String)
        case failed(PairingTrouble)
    }

    private enum Way {
        case scanned(PairingLink)
        /// Any page or app can open a link: its secret is ignored and codes are compared.
        case outside(PairingLink)
        case nearby(DiscoveredDevice)

        var name: String? {
            switch self {
            case .scanned(let link), .outside(let link): link.name
            case .nearby(let device): device.name
            }
        }
    }

    /// A PC that didn't answer for this long: time to say what to check.
    static let slowAfter = Duration.seconds(7)

    private(set) var step: Step = .looking
    /// PCs on this network with their pairing page open.
    private(set) var nearby: [DiscoveredDevice] = []
    /// A PC that started pairing itself. Its code shows once the user takes it up.
    private(set) var ask: Comparison?
    /// Connecting takes long.
    private(set) var isSlow = false
    /// Something was scanned that isn't one of our codes.
    private(set) var scannedSomethingElse = false

    @ObservationIgnored private let model: AppModel
    /// Starts the core if it doesn't run yet.
    @ObservationIgnored private let start: @MainActor () async throws -> Void
    @ObservationIgnored private let mayStart: @MainActor () -> Bool
    @ObservationIgnored private var lastWay: Way?
    /// Goes up with each try, so an answer to an earlier one changes nothing.
    @ObservationIgnored private var attempt = 0
    @ObservationIgnored private var isOpen = false
    @ObservationIgnored private var slowTimer: Task<Void, Never>?
    @ObservationIgnored private var hint: Task<Void, Never>?
    /// Calls that must reach the core in the order they were made.
    @ObservationIgnored private var line: Task<Void, Never>?

    init(model: AppModel, mayStart: @escaping @MainActor () -> Bool, start: @escaping @MainActor () async throws -> Void) {
        self.model = model
        self.mayStart = mayStart
        self.start = start
    }

    /// Whether iOS asked about the network before, so the core may look for PCs. Until then
    /// the user is told first why it will ask.
    var mayFindPCs: Bool { mayStart() }

    // MARK: The screen

    /// The pairing screen opened: look for PCs often, as long as it's there.
    func open() async {
        isOpen = true
        do {
            try await start()
            let found = try await model.attempt { node in
                node.setDiscoveryFast(fast: true)
                return node.discoveredDevices()
            }
            guard isOpen else {
                inOrder { $0.setDiscoveryFast(fast: false) }
                return
            }
            nearby = found.filter { $0.name?.isEmpty == false }
            if step == .looking { accept() }
        } catch let error as AppModel.NotRunning {
            if step == .looking { step = .failed(.notRunning(error)) }
        } catch {
            if step == .looking { step = .failed(.notRunning(.init(status: model.status))) }
        }
    }

    /// The pairing screen closed. A pairing that isn't finished ends with it.
    func close() {
        isOpen = false
        ask = nil
        attempt += 1
        lastWay = nil
        stopWaiting()
        step = .looking
        inOrder {
            $0.setDiscoveryFast(fast: false)
            $0.pairingCancel()
        }
    }

    /// Lets PCs start the pairing too, as long as the screen is open. The core makes a link
    /// for it that nobody needs to see. It ends by itself after five minutes, with an event.
    private func accept() {
        inOrder { _ = try? await $0.pairingStartQr() }
    }

    /// Back to the camera and the list.
    func reset() {
        let wasBusy = switch step {
        case .connecting, .comparing, .confirming: true
        case .looking, .paired, .failed: false
        }
        attempt += 1
        lastWay = nil
        stopWaiting()
        step = .looking
        if wasBusy { inOrder { $0.pairingCancel() } }
        if isOpen { accept() }
    }

    // MARK: Starting

    /// The camera saw a code.
    func scanned(_ text: String) {
        guard step == .looking else { return }
        guard let link = PairingLink(text) else {
            scannedSomethingElse = true
            hint?.cancel()
            hint = Task {
                guard (try? await Task.sleep(for: .seconds(3))) != nil else { return }
                scannedSomethingElse = false
            }
            return
        }
        go(.scanned(link))
    }

    func pick(_ device: DiscoveredDevice) {
        guard step == .looking else { return }
        go(.nearby(device))
    }

    /// The user agreed to pair with the PC of a link opened from outside.
    func join(_ link: PairingLink) {
        go(.outside(link))
    }

    func tryAgain() {
        if let lastWay {
            go(lastWay)
        } else {
            step = .looking
            if isOpen { Task { await open() } }
        }
    }

    private func go(_ way: Way) {
        attempt += 1
        let attempt = attempt
        lastWay = way
        scannedSomethingElse = false
        step = .connecting(name: way.name)
        waitForAnswer()
        let before = line
        Task {
            // The end of an earlier try mustn't reach the core after the start of this one.
            await before?.value
            do {
                try await start()
                switch way {
                case .scanned(let link): try await model.attempt { try await $0.pairingJoin(link: link.text) }
                case .outside(let link): try await model.attempt { try await $0.pairingJoinCompared(link: link.text) }
                case .nearby(let device): try await model.attempt { try await $0.pairingStartNearby(peer: device.id) }
                }
            } catch let error as NectarlinkError {
                // Once a code was shown the reason comes as an event, which knows more.
                guard attempt == self.attempt, case .connecting = step else { return }
                if error == .InvalidPairingLink {
                    fail(.notOurCode)
                } else {
                    await fail(PairingTrouble.failure(error), attempt)
                }
            } catch let error as AppModel.NotRunning {
                guard attempt == self.attempt else { return }
                fail(.notRunning(error))
            } catch {
                guard attempt == self.attempt else { return }
                fail(.notRunning(.init(status: model.status)))
            }
        }
    }

    // MARK: Comparing

    func answer(_ matches: Bool) {
        guard case .comparing(let comparison) = step else { return }
        let attempt = attempt
        if matches { step = .confirming(comparison) } else { fail(.codesDiffered) }
        Task {
            do {
                try await model.attempt {
                    try $0.pairingAnswer(peer: comparison.peer, code: comparison.code, codesMatch: matches)
                }
            } catch {
                // Without the answer no result would ever come.
                guard matches, attempt == self.attempt, case .confirming = step else { return }
                fail(PairingTrouble.from(.other(message: ""), unreached: nil, network: model.localNetwork))
            }
        }
    }

    /// The user wants to pair with the PC that asked.
    func compareAsk() {
        guard let ask else { return }
        attempt += 1
        lastWay = nil
        stopWaiting()
        step = .comparing(ask)
        self.ask = nil
    }

    func ignoreAsk() {
        guard let ask else { return }
        self.ask = nil
        inOrder { _ = try? $0.pairingAnswer(peer: ask.peer, code: ask.code, codesMatch: false) }
    }

    // MARK: Events

    func note(_ event: Event) {
        switch event {
        case .discovered(let device):
            nearby.removeAll { $0.id == device.id }
            if device.name?.isEmpty == false { nearby.append(device) }
        case .discoveryExpired(let id):
            nearby.removeAll { $0.id == id }
        case .pairingCode(let peer, let code, let device, let asked):
            let comparison = Comparison(peer: peer, code: code, name: device.name, system: PC.systemName(device.os))
            if asked {
                if isOpen { ask = comparison }
                return
            }
            guard isBusy else { return }
            stopWaiting()
            step = .comparing(comparison)
        case .paired(let device):
            ask = nil
            guard isBusy else { return }
            stopWaiting()
            if case .outside(let link)? = lastWay { LinkInbox(defaults: model.defaults).finish(link) }
            if case .scanned(let link)? = lastWay { LinkInbox(defaults: model.defaults).finish(link) }
            model.select(device.id)
            step = .paired(id: device.id, name: device.info.name)
        case .pairingFailed(let failure):
            ask = nil
            guard isBusy else {
                // Accepting lapsed: go on quietly while the screen is open.
                if failure == .expired, isOpen, step == .looking { accept() }
                return
            }
            let attempt = attempt
            Task { await fail(failure, attempt) }
        default: break
        }
    }

    private var isBusy: Bool {
        switch step {
        case .connecting, .comparing, .confirming: true
        case .looking, .paired, .failed: false
        }
    }

    // MARK: Ending

    private func fail(_ failure: PairingFailure, _ attempt: Int) async {
        var unreached: PairingUnreached?
        if failure == .unreachable {
            unreached = try? await model.attempt { $0.pairingUnreached() }
        }
        guard attempt == self.attempt, isBusy else { return }
        fail(.from(failure, unreached: unreached, network: model.localNetwork))
    }

    private func fail(_ trouble: PairingTrouble) {
        stopWaiting()
        step = .failed(trouble)
    }

    private func waitForAnswer() {
        stopWaiting()
        slowTimer = Task {
            guard (try? await Task.sleep(for: Self.slowAfter)) != nil else { return }
            isSlow = true
        }
    }

    private func stopWaiting() {
        slowTimer?.cancel()
        slowTimer = nil
        isSlow = false
    }

    /// For calls whose failure means nothing to the user, one after the other.
    private func inOrder(_ work: @escaping @Sendable (NectarlinkNode) async -> Void) {
        guard model.node != nil else { return }
        let before = line
        line = Task {
            await before?.value
            try? await model.attempt { await work($0) }
        }
    }

    #if DEBUG
    /// Puts a made-up step on screen, for previews and UI tests.
    func show(_ step: Step, ask: Comparison? = nil) {
        self.step = step
        self.ask = ask
    }
    #endif
}
