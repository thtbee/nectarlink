// SPDX-License-Identifier: GPL-3.0-or-later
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
                quietly { $0.setDiscoveryFast(fast: false) }
                return
            }
            nearby = found.filter { $0.name?.isEmpty == false }
        } catch let error as AppModel.NotRunning {
            if step == .looking { step = .failed(.notRunning(error)) }
        } catch {
            if step == .looking { step = .failed(.notRunning(.init(status: model.status))) }
        }
    }

    /// The pairing screen closed. A pairing that isn't finished ends with it.
    func close() {
        isOpen = false
        quietly { $0.setDiscoveryFast(fast: false) }
        reset()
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
        if wasBusy { quietly { $0.pairingCancel() } }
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
        Task {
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

    // MARK: Events

    func note(_ event: Event) {
        switch event {
        case .discovered(let device):
            nearby.removeAll { $0.id == device.id }
            if device.name?.isEmpty == false { nearby.append(device) }
        case .discoveryExpired(let id):
            nearby.removeAll { $0.id == id }
        case .pairingCode(let peer, let code, let device, _):
            guard isBusy else { return }
            stopWaiting()
            step = .comparing(.init(peer: peer, code: code, name: device.name, system: PC.systemName(device.os)))
        case .paired(let device):
            guard isBusy else { return }
            stopWaiting()
            if case .outside(let link)? = lastWay { LinkInbox(defaults: model.defaults).finish(link) }
            if case .scanned(let link)? = lastWay { LinkInbox(defaults: model.defaults).finish(link) }
            model.select(device.id)
            step = .paired(id: device.id, name: device.info.name)
        case .pairingFailed(let failure):
            guard isBusy else { return }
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

    /// For calls whose failure means nothing to the user.
    private func quietly(_ work: @escaping @Sendable (NectarlinkNode) -> Void) {
        guard model.node != nil else { return }
        Task { try? await model.attempt { work($0) } }
    }

    #if DEBUG
    /// Puts a made-up step on screen, for previews and UI tests.
    func show(_ step: Step, nearby: [DiscoveredDevice] = []) {
        self.step = step
        self.nearby = nearby
    }
    #endif
}
