// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import dnssd
import Foundation
import NectarlinkCore

/// Shows this iPhone to PCs through Apple's Bonjour while it takes a pairing, so one can be
/// started on the PC. What it says comes from the core, word for word.
///
/// Everything here runs on `queue`.
final class Announcer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "app.nectarlink.announcer")
    private var service: DNSServiceRef?
    private var current: BonjourAnnouncement?

    deinit {
        if let service { DNSServiceRefDeallocate(service) }
    }

    /// Announces this and nothing else from now on. Nil takes back what was announced.
    func announce(_ new: BonjourAnnouncement?) {
        queue.async { self.change(to: new) }
    }

    private func change(to new: BonjourAnnouncement?) {
        guard new != current else { return }
        withdraw()
        current = new
        if let new { register(new) }
    }

    private func withdraw() {
        if let service { DNSServiceRefDeallocate(service) }
        service = nil
    }

    private func register(_ announcement: BonjourAnnouncement) {
        guard let txt = Self.record(announcement.txt) else { return }
        // Under exactly this name or not at all: it's how a PC knows the device.
        let flags = DNSServiceFlags(kDNSServiceFlagsNoAutoRename)
        let context = Unmanaged.passUnretained(self).toOpaque()
        let status = txt.withUnsafeBytes { bytes in
            DNSServiceRegister(
                &service, flags, UInt32(kDNSServiceInterfaceIndexAny), announcement.instance, announcement.service, nil, nil,
                announcement.port.bigEndian, UInt16(bytes.count), bytes.baseAddress,
                { _, _, error, _, _, _, context in
                    guard error != kDNSServiceErr_NoError, let context else { return }
                    Unmanaged<Announcer>.fromOpaque(context).takeUnretainedValue().failed()
                }, context
            )
        }
        guard status == kDNSServiceErr_NoError, let service else {
            self.service = nil
            failed()
            return
        }
        DNSServiceSetDispatchQueue(service, queue)
    }

    /// The system's Bonjour service restarted, or its own entry from a moment ago is still
    /// there: once more in a second, if it's still wanted.
    private func failed() {
        withdraw()
        guard let wanted = current else { return }
        queue.asyncAfter(deadline: .now() + 1) { [weak self] in
            guard let self, current == wanted, service == nil else { return }
            register(wanted)
        }
    }

    /// A TXT record: each string after a byte with its length. Nil when one is too long for that.
    static func record(_ strings: [String]) -> Data? {
        var record = Data()
        for string in strings {
            guard let length = UInt8(exactly: string.utf8.count) else { return nil }
            record.append(length)
            record.append(contentsOf: string.utf8)
        }
        // An empty record is a single empty string.
        return record.isEmpty ? Data([0]) : record
    }
}
