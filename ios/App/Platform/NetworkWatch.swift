// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import Network

/// Tells what networks the iPhone is on, whenever that changes.
final class NetworkWatch: Sendable {
    struct Networks: Equatable, Sendable {
        /// A PC could be on one of them: Wi-Fi, a cable, a VPN, or the iPhone's own hotspot.
        var local: Bool
        /// Changes when the iPhone moves to another network, even of the same kind.
        var interfaces: [String]
    }

    private let monitor = NWPathMonitor()

    /// `changed` is called once at the start, then on each change.
    init(changed: @escaping @Sendable (Networks) -> Void) {
        monitor.pathUpdateHandler = { path in changed(Self.networks(path)) }
        monitor.start(queue: DispatchQueue(label: "app.nectarlink.network"))
    }

    deinit {
        monitor.cancel()
    }

    private static func networks(_ path: NWPath) -> Networks {
        let up = path.status == .satisfied
        let kinds: [NWInterface.InterfaceType] = [.wifi, .wiredEthernet, .other]
        let gateways = path.gateways.map(\.debugDescription)
        let hotspot = hotspotInterface()
        return Networks(
            local: (up && kinds.contains(where: path.usesInterfaceType)) || hotspot != nil,
            interfaces: path.availableInterfaces.map(\.name) + gateways + (hotspot.map { [$0] } ?? [])
        )
    }

    /// The interface of the iPhone's own hotspot while someone is on it. iOS doesn't list it
    /// among the networks: the iPhone gives that one instead of using it.
    static func hotspotInterface() -> String? {
        var first: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&first) == 0, let first else { return nil }
        defer { freeifaddrs(first) }
        for interface in sequence(first: first, next: \.pointee.ifa_next) {
            let name = String(cString: interface.pointee.ifa_name)
            guard name.hasPrefix("bridge"), let address = interface.pointee.ifa_addr,
                  Int32(address.pointee.sa_family) == AF_INET, Int32(interface.pointee.ifa_flags) & IFF_UP != 0
            else { continue }
            return name
        }
        return nil
    }
}
