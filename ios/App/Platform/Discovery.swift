// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import dnssd
import Foundation
import Network

/// Finds PCs on the network through Apple's Bonjour, which needs no permission of its own
/// beyond "Local Network" (the core's own multicast would need one from Apple).
///
/// Everything here runs on `queue`.
final class Discovery: @unchecked Sendable {
    static let service = "_nectarlink._udp"
    /// Where a PC puts its name while its pairing page is open.
    static let nameKey = "user-data"

    /// A PC that answered.
    struct Sighting: Equatable, Sendable {
        /// The PC's ID as Bonjour spells it.
        let id: String
        /// With an interface after a `%` where one is needed: "fe80::1%en0".
        let addresses: [String]
        let port: UInt16
        /// Only while its pairing page is open.
        let name: String?
    }

    enum Event: Equatable, Sendable {
        case seen(Sighting)
        case lost(String)
        /// Whether iOS lets the app see the network.
        case access(Bool)
    }

    private let queue = DispatchQueue(label: "app.nectarlink.discovery")
    private let report: @Sendable (Event) -> Void
    private var browser: NWBrowser?
    private var resolvers: [String: BonjourResolver] = [:]
    private var names: [String: String] = [:]
    private var sent: [String: Sighting] = [:]

    init(report: @escaping @Sendable (Event) -> Void) {
        self.report = report
    }

    /// Starts looking, or looks again from the start: after the app was suspended, and
    /// after the network changed, what was found before may be gone.
    func start() {
        queue.async { self.restart() }
    }

    func stop() {
        queue.async { self.clear() }
    }

    private func clear() {
        browser?.stateUpdateHandler = nil
        browser?.browseResultsChangedHandler = nil
        browser?.cancel()
        browser = nil
        for resolver in resolvers.values { resolver.stop() }
        resolvers = [:]
        names = [:]
        for id in sent.keys { report(.lost(id)) }
        sent = [:]
    }

    private func restart() {
        clear()
        let parameters = NWParameters()
        parameters.includePeerToPeer = false
        let browser = NWBrowser(for: .bonjourWithTXTRecord(type: Self.service, domain: nil), using: parameters)
        browser.stateUpdateHandler = { [weak self] state in self?.changed(state) }
        browser.browseResultsChangedHandler = { [weak self] results, _ in self?.found(results) }
        self.browser = browser
        browser.start(queue: queue)
    }

    private func changed(_ state: NWBrowser.State) {
        switch state {
        case .ready:
            report(.access(true))
        case .waiting(let error):
            if Self.isRefusal(error) { report(.access(false)) }
        case .failed(let error):
            if Self.isRefusal(error) {
                report(.access(false))
            } else {
                // The system's Bonjour service restarted: a new browser finds it again.
                queue.asyncAfter(deadline: .now() + 1) { [weak self] in
                    guard let self, browser != nil else { return }
                    restart()
                }
            }
        case .setup, .cancelled: break
        @unknown default: break
        }
    }

    static func isRefusal(_ error: NWError) -> Bool {
        if case .dns(let code) = error { return code == DNSServiceErrorType(kDNSServiceErr_PolicyDenied) }
        return false
    }

    private func found(_ results: Set<NWBrowser.Result>) {
        var present: Set<String> = []
        for result in results {
            guard case .service(let id, let type, let domain, _) = result.endpoint else { continue }
            present.insert(id)
            let name = Self.name(in: result.metadata)
            let renamed = names[id] != name
            names[id] = name
            if resolvers[id] == nil {
                let resolver = BonjourResolver(name: id, type: type, domain: domain, queue: queue) { [weak self] addresses, port in
                    self?.resolved(id, addresses, port)
                }
                resolvers[id] = resolver
                resolver.start()
            } else if renamed, let before = sent[id] {
                resolved(id, before.addresses, before.port)
            }
        }
        for id in resolvers.keys where !present.contains(id) {
            resolvers.removeValue(forKey: id)?.stop()
            names[id] = nil
            if sent.removeValue(forKey: id) != nil { report(.lost(id)) }
        }
    }

    private func resolved(_ id: String, _ addresses: [String], _ port: UInt16) {
        let sighting = Sighting(id: id, addresses: addresses, port: port, name: names[id])
        guard sent[id] != sighting else { return }
        sent[id] = sighting
        report(.seen(sighting))
    }

    /// A PC's ID as the core writes it. Bonjour carries the same 32 bytes in ordinary base32,
    /// the core in z-base-32: the same digits in another alphabet.
    static func deviceID(_ bonjourName: String) -> String {
        String(bonjourName.lowercased().map { character in
            guard let digit = base32.firstIndex(of: character) else { return character }
            return zBase32[digit]
        })
    }

    private static let base32 = Array("abcdefghijklmnopqrstuvwxyz234567")
    private static let zBase32 = Array("ybndrfg8ejkmcpqxot1uwisza345h769")

    static func name(in metadata: NWBrowser.Result.Metadata) -> String? {
        guard case .bonjour(let record) = metadata, let name = record[nameKey], !name.isEmpty else { return nil }
        return name
    }
}

/// Turns one Bonjour name into addresses and a port, and keeps them up to date while the PC
/// is there. Runs on the queue it's given.
final class BonjourResolver: @unchecked Sendable {
    private let name: String
    private let type: String
    private let domain: String
    private let queue: DispatchQueue
    private let resolved: ([String], UInt16) -> Void
    private var service: DNSServiceRef?
    private var lookup: DNSServiceRef?
    private var host: String?
    private var port: UInt16 = 0
    private var addresses: Set<String> = []

    init(name: String, type: String, domain: String, queue: DispatchQueue, resolved: @escaping ([String], UInt16) -> Void) {
        self.name = name
        self.type = type
        self.domain = domain
        self.queue = queue
        self.resolved = resolved
    }

    deinit {
        // `stop` came first: a callback after this would find nobody here.
        assert(service == nil && lookup == nil)
    }

    func start() {
        let context = Unmanaged.passUnretained(self).toOpaque()
        let status = DNSServiceResolve(&service, 0, 0, name, type, domain, { _, _, _, error, _, host, port, _, _, context in
            guard error == kDNSServiceErr_NoError, let host, let context else { return }
            Unmanaged<BonjourResolver>.fromOpaque(context).takeUnretainedValue()
                .found(host: String(cString: host), port: UInt16(bigEndian: port))
        }, context)
        guard status == kDNSServiceErr_NoError, let service else {
            self.service = nil
            return
        }
        DNSServiceSetDispatchQueue(service, queue)
    }

    func stop() {
        if let service { DNSServiceRefDeallocate(service) }
        if let lookup { DNSServiceRefDeallocate(lookup) }
        service = nil
        lookup = nil
    }

    private func found(host: String, port: UInt16) {
        guard host != self.host || port != self.port else { return }
        self.host = host
        self.port = port
        addresses = []
        if let lookup { DNSServiceRefDeallocate(lookup) }
        lookup = nil
        let context = Unmanaged.passUnretained(self).toOpaque()
        let both = DNSServiceProtocol(kDNSServiceProtocol_IPv4 | kDNSServiceProtocol_IPv6)
        let status = DNSServiceGetAddrInfo(&lookup, 0, 0, both, host, { _, flags, _, error, _, address, _, context in
            guard error == kDNSServiceErr_NoError, let address, let context,
                  let text = BonjourResolver.text(address)
            else { return }
            Unmanaged<BonjourResolver>.fromOpaque(context).takeUnretainedValue().found(
                text,
                gone: flags & DNSServiceFlags(kDNSServiceFlagsAdd) == 0,
                more: flags & DNSServiceFlags(kDNSServiceFlagsMoreComing) != 0
            )
        }, context)
        guard status == kDNSServiceErr_NoError, let lookup else {
            self.lookup = nil
            return
        }
        DNSServiceSetDispatchQueue(lookup, queue)
    }

    private func found(_ address: String, gone: Bool, more: Bool) {
        if gone { addresses.remove(address) } else { addresses.insert(address) }
        if !more, !addresses.isEmpty { resolved(addresses.sorted(), port) }
    }

    /// "192.168.1.5", or "fe80::1%en0" for one that means nothing without its interface.
    static func text(_ address: UnsafePointer<sockaddr>) -> String? {
        let size = switch Int32(address.pointee.sa_family) {
        case AF_INET: MemoryLayout<sockaddr_in>.size
        case AF_INET6: MemoryLayout<sockaddr_in6>.size
        default: 0
        }
        guard size > 0 else { return nil }
        var buffer = [CChar](repeating: 0, count: Int(NI_MAXHOST))
        guard getnameinfo(address, socklen_t(size), &buffer, socklen_t(buffer.count), nil, 0, NI_NUMERICHOST) == 0 else { return nil }
        return String(decoding: buffer.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
    }
}
