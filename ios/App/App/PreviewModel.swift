// SPDX-License-Identifier: GPL-3.0-or-later
#if DEBUG
import Foundation
import NectarlinkCore

/// Made-up states for Xcode's previews and the UI tests. The app you install has none of it.
///
/// UI tests start the app with `-nl-ui-test <state>`; the states are `PreviewModel.State`.
enum PreviewModel {
    enum State: String, CaseIterable, Sendable {
        /// Just installed: the welcome pages.
        case firstRun = "first-run"
        /// Looked around first: Home without a PC.
        case noPC = "no-pc"
        case connected
        case connecting
        case offline
        case twoPCs = "two-pcs"
        /// Files going both ways, one waiting, one that failed.
        case transfers
        case networkRefused = "network-refused"
        case pcTooOld = "pc-too-old"
        case needsPairingAgain = "needs-pairing-again"
        case startFailed = "start-failed"
        /// Restarted and not unlocked since.
        case locked
        /// Pairing, at each of its steps.
        case pair
        case pairConnecting = "pair-connecting"
        case pairCompare = "pair-compare"
        case paired
        case pairNoAnswer = "pair-no-answer"
        case pairNoNetwork = "pair-no-network"
        case pairNetworkRefused = "pair-network-refused"
        case pairTooOld = "pair-too-old"
        /// A link from the Camera app.
        case pairLink = "pair-link"
        /// The PC looks for this iPhone.
        case ringing
        case linkArrived = "link-arrived"
        case unlockAsked = "unlock-asked"
    }

    /// The state asked for on the command line.
    static func requested(in arguments: [String] = ProcessInfo.processInfo.arguments) -> State? {
        guard let flag = arguments.firstIndex(of: "-nl-ui-test"), arguments.indices.contains(flag + 1) else { return nil }
        return State(rawValue: arguments[flag + 1])
    }

    static let studio = "studio-pc"
    static let laptop = "laptop"

    @MainActor
    static func make(_ state: State = .connected) -> AppModel {
        // A store of its own, empty each time: a test never sees what another one left.
        let suite = "app.nectarlink.preview"
        let defaults = UserDefaults(suiteName: suite) ?? .standard
        defaults.removePersistentDomain(forName: suite)
        let model = AppModel(defaults: defaults)
        switch state {
        case .firstRun, .noPC:
            model.setStatus(.idle)
        case .connected:
            model.preview(PreviewNode(), pcs: [pc()])
        case .connecting:
            model.preview(PreviewNode(), pcs: [pc(connection: .connecting)])
        case .offline:
            model.preview(PreviewNode(), pcs: [pc(connection: .offline(lastSeen: .now.addingTimeInterval(-3600)))])
        case .twoPCs:
            let second = PC(id: laptop, name: "Laptop", kind: .laptop, os: "linux", pairedAt: .now, connection: .offline(lastSeen: .now))
            model.preview(PreviewNode(), pcs: [pc(), second])
        case .transfers:
            model.preview(PreviewNode(), pcs: [pc()])
            model.apply(transfers.map { .transfer(transfer: $0) })
        case .networkRefused:
            model.preview(PreviewNode(), pcs: [pc(connection: .offline(lastSeen: nil))])
            model.localNetwork = .refused
        case .pcTooOld:
            var old = pc(connection: .offline(lastSeen: nil))
            old.needsUpdate = true
            old.reconnect = false
            model.preview(PreviewNode(), pcs: [old])
        case .needsPairingAgain:
            model.setStatus(.needsPairingAgain)
        case .startFailed:
            model.setStatus(.failed)
        case .locked:
            model.setStatus(.waitingForUnlock)
        case .pair, .pairConnecting, .pairCompare, .paired, .pairNoAnswer, .pairNoNetwork, .pairTooOld:
            model.startPreview()
        case .pairNetworkRefused:
            model.startPreview()
            model.localNetwork = .refused
        case .pairLink:
            break
        case .ringing:
            model.preview(PreviewNode(), pcs: [pc()])
            model.apply([.ring(id: studio, on: true)])
        case .linkArrived:
            model.preview(PreviewNode(), pcs: [pc()])
            if let url = URL(string: "https://nectarlink.org/guide") {
                model.arrivals.add(Arrival(id: "link", pc: studio, pcName: "Studio PC", kind: .link(url)))
            }
        case .unlockAsked:
            model.preview(PreviewNode(), pcs: [pc()])
            let desk = model.unlockDesk
            Task { _ = await desk.ask(UnlockQuestion(.unlock, pc: studio, pcName: "Studio PC", accountName: "Alex")) }
        }
        model.welcomeSeen = state != .firstRun
        return model
    }

    /// Opens the pairing sheet at the step `state` is about.
    @MainActor
    static func prepare(_ flow: PairingFlow, _ router: Router, _ state: State) {
        let compared = PairingFlow.Comparison(peer: studio, code: "482913", name: "Studio PC", system: "Windows")
        let trouble = { (failure: PairingFailure, why: PairingUnreached?, network: AppModel.LocalNetwork) in
            PairingFlow.Step.failed(.from(failure, unreached: why, network: network))
        }
        let step: PairingFlow.Step? = switch state {
        case .pair: .looking
        case .pairConnecting: .connecting(name: "Studio PC")
        case .pairCompare: .comparing(compared)
        case .paired: .paired(id: studio, name: "Studio PC")
        case .pairNoAnswer: trouble(.unreachable, .noAnswer, .ok)
        case .pairNoNetwork: trouble(.unreachable, .noNetwork, .noWifi)
        case .pairNetworkRefused: trouble(.unreachable, .noAnswer, .refused)
        case .pairTooOld: trouble(.tooOld, nil, .ok)
        default: nil
        }
        if let step {
            flow.show(step)
            router.sheet = .pair
        }
        if state == .pairLink, let link = PairingLink("nectarlink://pair?v=0&id=\(studio)&s=c2VjcmV0&n=Studio%20PC") {
            router.sheet = .pairFromLink(link)
        }
    }

    static func pc(connection: PC.Connection = .connected(.init(roundTrip: 4))) -> PC {
        var pc = PC(id: studio, name: "Studio PC", os: "windows", osVersion: "11", connection: connection)
        pc.canWake = true
        pc.capabilities = Set(CoreSnapshot.asked)
        pc.features = [
            "device.find_phone", "device.battery", "device.pc_actions", "device.pc_hibernate", "device.pc_shutdown",
            "device.pc_restart", "device.pc_screen_off", "device.links_to_pc", "device.links_to_phone", "clipboard.pc_to_phone",
            "files.send", "media.pc_control", "media.pc_audio", "input.remote", "input.gestures", "input.deck",
        ].map { Feature(id: $0, status: .available) }
        if pc.isConnected {
            pc.battery = Battery(level: 82, charging: true, plugged: "ac")
            pc.players = [
                MediaPlayer(
                    id: "player", app: "Music", title: "Morning Light", artist: "The Example Band", album: nil,
                    playing: true, duration: 214_000, position: 61_000,
                    actions: [.play, .pause, .next, .previous, .seek], artKey: nil, art: nil
                ),
            ]
        }
        pc.deck = DeckLayout(pages: [
            DeckPage(id: "1", name: "Main", tiles: [
                DeckTile(id: "mute", label: "Mute", icon: "volume_off", color: "primary", kind: "toggle", image: nil),
                DeckTile(id: "lock", label: "Lock", icon: "lock", color: "primary", kind: "action", image: nil),
                DeckTile(id: "script", label: "Backup", icon: "terminal", color: "primary", kind: "command", image: nil, needsCommands: true),
            ]),
        ])
        pc.deckState = DeckState(
            playing: true, volume: 40, muted: false, micMuted: false,
            outputDevices: [AudioOutputDevice(id: "speakers", name: "Speakers", isDefault: true)],
            togglesOn: [], wifi: true, bluetooth: true, locked: false
        )
        return pc
    }

    static var transfers: [Transfer] {
        [
            transfer("1", .outgoing, ["Holiday.mov"], total: 2_400_000_000, done: 900_000_000, .running),
            transfer("2", .incoming, ["Invoice.pdf"], total: 240_000, done: 240_000, .done(saved: ["Invoice.pdf"])),
            transfer("3", .outgoing, ["Photo.heic"], total: 3_100_000, done: 0, .waiting),
            transfer("4", .outgoing, ["Notes.txt"], total: 900, done: 0, .failed(reason: "noSpace")),
        ]
    }

    static func transfer(
        _ id: String, _ direction: TransferDirection, _ names: [String], total: UInt64, done: UInt64, _ status: TransferStatus
    ) -> Transfer {
        Transfer(
            id: id, deviceId: studio, direction: direction, names: names, files: UInt32(names.count), total: total, done: done,
            status: status, recording: false, markers: [], openOnArrival: false, shareOnArrival: false
        )
    }
}

/// A core that isn't there: it answers what a screen reads with something believable and
/// takes what a screen asks for without doing it. A call that isn't overridden here would
/// crash, so a screen that starts to use one adds it.
final class PreviewNode: NectarlinkNode, @unchecked Sendable {
    /// Where its events go. Set before anything else uses it.
    nonisolated(unsafe) var send: (@MainActor @Sendable ([Event]) -> Void)?

    convenience init() { self.init(noHandle: .init()) }

    private static let studioInfo = DeviceInfo(
        name: "Studio PC", kind: .desktop, os: "windows", osVersion: "11", model: nil, accent: nil
    )

    override func deviceId() -> String { "this-iphone" }
    override func pairedDevices() throws -> [PairedDevice] { [] }
    override func replacedDevices() throws -> [ReplacedDevice] { [] }
    override func discoveredDevices() -> [DiscoveredDevice] { [DiscoveredDevice(id: PreviewModel.studio, name: "Studio PC")] }
    override func peerOffers(id: String, capability: String) throws -> Bool { true }
    override func capabilities(id: String) throws -> [Feature] { [] }
    override func setReconnect(id: String, on: Bool) throws {}
    override func unpair(id: String) async throws {}
    override func wake(id: String, network: UInt64?) async throws {}
    override func ring(id: String, on: Bool) async throws {}
    override func refresh() async {}
    override func networkChanged() async {}
    override func shutdown() async {}
    override func suspend(deadlineMs: UInt32) async {}
    override func resume() async {}
    override func stopRinging() async throws {}
    override func reportLogAnswer(id: String, share: Bool) async throws {}
    override func unlockFromPhone(id: String) async throws {}
    override func setAwayMode(enabled: Bool) {}
    override func updateDeviceInfo(info: DeviceInfo) async {}

    override func setDiscoveryFast(fast: Bool) {}
    override func pairingStartQr() async throws -> String { "" }
    override func pairingJoin(link: String) async throws {}
    override func pairingJoinCompared(link: String) async throws { await showCode() }
    override func pairingStartNearby(peer: String) async throws { await showCode() }
    override func pairingUnreached() -> PairingUnreached? { nil }
    override func pairingAnswer(peer: String, code: String, codesMatch: Bool) throws {
        guard codesMatch else { return }
        let device = PairedDevice(
            id: PreviewModel.studio, info: Self.studioInfo, pairedAt: 1, link: .online(relayed: false, rttMs: 4),
            canWake: true, reconnect: true
        )
        Task { await send?([.deviceAdded(device: device), .paired(device: device)]) }
    }

    private func showCode() async {
        await send?([.pairingCode(peer: PreviewModel.studio, code: "482913", device: Self.studioInfo, asked: false)])
    }

    override func pairingCancel() {}

    override func sendQueue(peerId: String?) throws -> [FfiQueueItem] { [] }
    override func clipboardHistoryEnabled() -> Bool { true }
    override func clipboardHistory(query: String?) -> [ClipboardHistoryEntry] { [] }
}

extension AppModel {
    /// Puts made-up PCs in, connected to a core that does nothing.
    func preview(_ node: NectarlinkNode, pcs: [PC]) {
        (node as? PreviewNode)?.send = { [weak self] events in self?.apply(events) }
        setPreviewNode(node)
        show(CoreSnapshot(pcs: pcs))
        setStatus(.running)
    }

    /// Stands in for the core's first start.
    func startPreview() {
        if node == nil { preview(PreviewNode(), pcs: []) }
    }
}
#endif
