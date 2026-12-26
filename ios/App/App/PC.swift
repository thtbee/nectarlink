// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkCore

/// A paired PC, as the screens show it.
struct PC: Identifiable, Hashable, Sendable {
    /// How the PC is connected right now. The iPhone knows three states and no other.
    enum Connection: Hashable, Sendable {
        case connected(Route)
        case connecting
        case offline(lastSeen: Date?)
    }

    /// The way a connection takes.
    struct Route: Hashable, Sendable {
        /// Through a relay on the internet, not the same network.
        var relayed = false
        /// There and back, in milliseconds.
        var roundTrip = 0
    }

    let id: String
    var name: String
    var kind: DeviceKind
    /// "windows", "linux", "macos", or what a newer PC says.
    var os: String
    var osVersion: String
    var model: String?
    var pairedAt: Date
    var connection: Connection
    /// There are addresses to wake it with.
    var canWake = false
    /// The iPhone connects to it by itself. Off after "Stop reconnecting", or while the PC is too old.
    var reconnect = true
    /// The PC removed this iPhone: nothing connects until they're paired again.
    var removedByPeer = false
    /// The PC went back to a version that doesn't understand an iPhone that sleeps.
    var needsUpdate = false
    var battery: Battery?
    var features: [Feature] = []
    var players: [MediaPlayer] = []
    var deck: DeckLayout?
    var deckState: DeckState?
    /// Its audio outputs, each with its own volume. Only while their list is open.
    var outputs: [PcOutput]?
    /// It's ringing because this iPhone asked it to.
    var isRinging = false
    /// The capabilities it announced when it last connected. See `offers`.
    var capabilities: Set<String> = []

    init(
        id: String,
        name: String,
        kind: DeviceKind = .desktop,
        os: String = "windows",
        osVersion: String = "",
        model: String? = nil,
        pairedAt: Date = .distantPast,
        connection: Connection = .offline(lastSeen: nil)
    ) {
        self.id = id
        self.name = name
        self.kind = kind
        self.os = os
        self.osVersion = osVersion
        self.model = model
        self.pairedAt = pairedAt
        self.connection = connection
    }

    init(_ device: PairedDevice) {
        self.init(
            id: device.id,
            name: device.info.name,
            kind: device.info.kind,
            os: device.info.os,
            osVersion: device.info.osVersion,
            model: device.info.model,
            pairedAt: Date(timeIntervalSince1970: TimeInterval(device.pairedAt)),
            connection: Connection(device.link)
        )
        canWake = device.canWake
        reconnect = device.reconnect
        removedByPeer = device.removedByPeer
        needsUpdate = device.tooOld
    }

    var isConnected: Bool {
        if case .connected = connection { true } else { false }
    }

    /// "Windows", "Linux" or "macOS", as people write it.
    var systemName: String { Self.systemName(os) }

    static func systemName(_ os: String) -> String {
        switch os {
        case "windows": "Windows"
        case "linux": "Linux"
        case "macos": "macOS"
        default: os.capitalized
        }
    }

    /// Whether it announced this capability (docs/protocol/capabilities.json) when it last
    /// connected: false when its app is too old for it.
    func offers(_ capability: String) -> Bool {
        capabilities.contains(capability)
    }

    func status(of feature: String) -> FeatureStatus? {
        features.first { $0.id == feature }?.status
    }

    /// Works with this PC now, without limits.
    func has(_ feature: String) -> Bool {
        status(of: feature) == .available
    }

    /// Works with this PC now, fully or with a limit.
    func canUse(_ feature: String) -> Bool {
        switch status(of: feature) {
        case .available?, .partial?: true
        case .locked?, .unsupported?, nil: false
        }
    }
}

extension PC.Connection {
    init(_ link: NectarlinkCore.Link) {
        switch link {
        case .offline(let lastSeen):
            self = .offline(lastSeen: lastSeen.map { Date(timeIntervalSince1970: TimeInterval($0)) })
        case .connecting:
            self = .connecting
        case .online(let relayed, _, _, _, let roundTrip):
            self = .connected(.init(relayed: relayed, roundTrip: Int(roundTrip)))
        }
    }
}

extension Array where Element == PC {
    /// Folds one core event into the list. Events for a PC that isn't in it are for one
    /// that was just unpaired, and change nothing.
    mutating func apply(_ event: Event) {
        switch event {
        case .deviceAdded(let device):
            // Paired again: what it says about itself is new, and its live state comes as events.
            let added = PC(device)
            if let index = firstIndex(where: { $0.id == added.id }) {
                self[index] = added
            } else {
                append(added)
            }
        case .deviceRemoved(let id):
            removeAll { $0.id == id }
        case .linkChanged(let id, let link):
            change(id) { pc in
                pc.connection = .init(link)
                if case .offline = pc.connection {
                    // What plays there isn't known any more, and it says so again when it's back.
                    pc.players = []
                    pc.isRinging = false
                    pc.outputs = nil
                }
            }
        case .peerInfoChanged(let id, let info):
            change(id) {
                $0.name = info.name
                $0.kind = info.kind
                $0.os = info.os
                $0.osVersion = info.osVersion
                $0.model = info.model
            }
        case .battery(let id, let battery):
            change(id) { $0.battery = battery }
        case .capabilities(let id, let features):
            change(id) { $0.features = features }
        case .mediaChanged(let id, let players):
            change(id) { $0.players = players }
        case .wakeInfoChanged(let id, let canWake):
            change(id) { $0.canWake = canWake }
        case .reconnectChanged(let id, let on):
            change(id) { $0.reconnect = on }
        case .removedByPeer(let id, let removed):
            change(id) { $0.removedByPeer = removed }
        case .tooOldChanged(let id, let tooOld):
            change(id) { $0.needsUpdate = tooOld }
        case .remoteRing(let id, let on):
            change(id) { $0.isRinging = on }
        case .deckLayout(let id, let layout):
            change(id) { $0.deck = layout }
        case .deckState(let id, let state):
            change(id) { $0.deckState = state }
        case .pcOutputs(let id, let outputs):
            change(id) { $0.outputs = outputs }
        default:
            break
        }
    }

    private mutating func change(_ id: String, _ edit: (inout PC) -> Void) {
        guard let index = firstIndex(where: { $0.id == id }) else { return }
        edit(&self[index])
    }
}
