// SPDX-License-Identifier: GPL-3.0-or-later
import Foundation

/// What the extensions know of the app: the PCs, their state when the app last ran, and the
/// Deck's tiles. The app writes it, the share sheet and the Controls read it.
public struct Snapshot: Codable, Equatable, Sendable {
    public static let currentVersion = 1

    public enum Link: String, Codable, Sendable {
        case connected, connecting, offline
    }

    public struct Tile: Codable, Equatable, Hashable, Identifiable, Sendable {
        public var id: String
        public var label: String
        public var icon: String
        /// The name of the Deck page it's on.
        public var page: String

        public init(id: String, label: String, icon: String, page: String) {
            self.id = id
            self.label = label
            self.icon = icon
            self.page = page
        }
    }

    public struct PC: Codable, Equatable, Hashable, Identifiable, Sendable {
        public var id: String
        public var name: String
        /// "windows", "linux", "macos".
        public var os: String
        public var link: Link
        public var lastSeenMs: Int64?
        public var canWake: Bool
        public var deck: [Tile]
        /// Where it was on the network when it was last connected, `192.168.1.5:41641`: only for
        /// a PC the share sheet may send to by itself.
        public var addresses: [String]?

        public init(
            id: String, name: String, os: String, link: Link, lastSeenMs: Int64? = nil, canWake: Bool = false, deck: [Tile] = [], addresses: [String]? = nil
        ) {
            self.id = id
            self.name = name
            self.os = os
            self.link = link
            self.lastSeenMs = lastSeenMs
            self.canWake = canWake
            self.deck = deck
            self.addresses = addresses
        }

        enum CodingKeys: String, CodingKey {
            case id, name, os, link, deck, addresses
            case lastSeenMs = "last_seen_ms"
            case canWake = "can_wake"
        }
    }

    public var version: Int
    public var writtenMs: Int64
    /// A PC was connected at least once on this iPhone, so iOS has asked about the local
    /// network. Until then an action from outside has to open the app.
    public var connectedOnce: Bool
    /// The PC in use.
    public var selected: String?
    public var pcs: [PC]

    public init(writtenMs: Int64, connectedOnce: Bool, selected: String?, pcs: [PC]) {
        version = Self.currentVersion
        self.writtenMs = writtenMs
        self.connectedOnce = connectedOnce
        self.selected = selected
        self.pcs = pcs
    }

    enum CodingKeys: String, CodingKey {
        case version, selected, pcs
        case writtenMs = "written_ms"
        case connectedOnce = "connected_once"
    }

    /// The PC in use, or the first.
    public var selectedPC: PC? {
        pcs.first { $0.id == selected } ?? pcs.first
    }

    /// Whether it says the same as `other`, whenever each was written.
    public func saysTheSame(as other: Snapshot) -> Bool {
        var other = other
        other.writtenMs = writtenMs
        return self == other
    }

    /// Reads it from the app group. Nil before the app wrote one, before the first unlock
    /// after a restart, and when a newer app wrote it in a way this extension can't read.
    public static func read(from url: URL? = AppGroup.snapshot) -> Snapshot? {
        guard let url, let data = try? Data(contentsOf: url),
              let snapshot = try? JSONDecoder().decode(Snapshot.self, from: data),
              snapshot.version == currentVersion
        else { return nil }
        return snapshot
    }

    /// Replaces the file in one step, so a reader never sees half of it.
    public func write(to url: URL) throws {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        try encoder.encode(self).write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
