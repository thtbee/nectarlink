// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import os

/// Keeps the file the extensions read up to date.
actor SnapshotWriter {
    private let file: URL?
    private var last: Snapshot?
    private let written: @Sendable () -> Void
    private static let log = Logger(subsystem: "app.nectarlink", category: "snapshot")

    /// `written` is called after the file changed, to refresh what shows it.
    init(file: URL?, written: @escaping @Sendable () -> Void = {}) {
        self.file = file
        self.written = written
        last = Snapshot.read(from: file)
    }

    /// - Parameter anyway: Also when only its time is new. That's how old the widgets say it is.
    func write(_ snapshot: Snapshot, anyway: Bool = false) {
        guard let file, anyway || last?.saysTheSame(as: snapshot) != true else { return }
        do {
            try snapshot.write(to: file)
            last = snapshot
            written()
        } catch {
            Self.log.error("can't write the snapshot: \(error.localizedDescription, privacy: .public)")
        }
    }
}

extension Snapshot {
    init(pcs: [Snapshot.PC], selected: String?, connectedOnce: Bool, at now: Date = .now) {
        self.init(
            writtenMs: Int64(now.timeIntervalSince1970 * 1000),
            connectedOnce: connectedOnce,
            selected: selected,
            pcs: pcs
        )
    }
}

extension Snapshot.PC {
    init(_ pc: NectarLink.PC) {
        let link: Snapshot.Link
        var lastSeen: Int64?
        switch pc.connection {
        case .connected: link = .connected
        case .connecting: link = .connecting
        case .offline(let seen):
            link = .offline
            lastSeen = seen.map { Int64($0.timeIntervalSince1970 * 1000) }
        }
        self.init(
            id: pc.id, name: pc.name, os: pc.os, link: link, lastSeenMs: lastSeen, canWake: pc.canWake,
            deck: (pc.deck?.pages ?? []).flatMap { page in
                page.tiles.map { Snapshot.Tile(id: $0.id, label: $0.label, icon: $0.icon, page: page.name) }
            },
            isLaptop: pc.kind == .laptop, battery: pc.battery.map { Int($0.level) }, isCharging: pc.battery?.charging
        )
    }
}
