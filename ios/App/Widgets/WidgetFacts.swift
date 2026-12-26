// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkShared
import WidgetKit

/// What a widget shows of a PC. A widget can't reach a PC, and the app does only while it's
/// open: so it says when the PC was seen last, and never that it's connected.
struct PCFacts: Equatable, Sendable {
    var id: String
    var name: String
    var isLaptop: Bool
    /// When the PC was connected last. Nil when it never was on this iPhone.
    var seen: Date?
    /// In percent, as it was then.
    var battery: Int?
    var isCharging: Bool
    var canWake: Bool

    init(_ pc: Snapshot.PC, in snapshot: Snapshot) {
        id = pc.id
        name = pc.name
        isLaptop = pc.isLaptop ?? false
        seen = pc.seen(in: snapshot)
        battery = pc.battery
        isCharging = pc.isCharging ?? false
        canWake = pc.canWake
    }
}

/// One moment of the PC widget.
struct PCEntry: TimelineEntry, Equatable {
    var date: Date
    /// Nil when none is paired, or the one chosen isn't any more.
    var pc: PCFacts?
    /// Why the last tap didn't work, for a moment.
    var note: String?

    /// What to show from now on: a note goes by itself.
    static func timeline(_ snapshot: Snapshot?, chosen: String?, note: String?, now: Date) -> [PCEntry] {
        let pc = snapshot.flatMap { snapshot in
            (chosen.map { id in snapshot.pcs.first { $0.id == id } } ?? snapshot.selectedPC).map { PCFacts($0, in: snapshot) }
        }
        let quiet = PCEntry(date: now, pc: pc)
        guard let note else { return [quiet] }
        var after = quiet
        after.date = now.addingTimeInterval(ControlNotes.lifetime)
        return [PCEntry(date: now, pc: pc, note: note), after]
    }
}

/// One moment of the Deck widget.
struct DeckEntry: TimelineEntry, Equatable {
    struct Tile: Equatable, Identifiable, Sendable {
        /// As in `DeckTileEntity`.
        let id: String
        let label: String
        let symbol: String
    }

    var date: Date
    /// The PC the tiles are of. Nil when they're of several, or there is none.
    var pc: PCFacts?
    var tiles: [Tile]
    var note: String?

    /// The tiles that were chosen, or the first ones of the PC in use. A tile that isn't on the
    /// Deck any more is left out: pressing it would do nothing.
    static func timeline(_ snapshot: Snapshot?, chosen: [String], room: Int, note: String?, now: Date) -> [DeckEntry] {
        var pcs: [Snapshot.PC] = []
        var tiles: [Tile] = []
        if let snapshot {
            if chosen.isEmpty {
                if let pc = snapshot.selectedPC {
                    pcs = [pc]
                    tiles = pc.deck.map { Tile($0, of: pc) }
                }
            } else {
                for id in chosen {
                    guard let parts = DeckTileEntity.parts(of: id), let pc = snapshot.pcs.first(where: { $0.id == parts.pc }),
                          let tile = pc.deck.first(where: { $0.id == parts.tile })
                    else { continue }
                    tiles.append(Tile(tile, of: pc))
                    if !pcs.contains(where: { $0.id == pc.id }) { pcs.append(pc) }
                }
            }
        }
        let facts = snapshot.flatMap { snapshot in pcs.count == 1 ? PCFacts(pcs[0], in: snapshot) : nil }
        let quiet = DeckEntry(date: now, pc: facts, tiles: Array(tiles.prefix(room)))
        guard let note else { return [quiet] }
        var noted = quiet, after = quiet
        noted.note = note
        after.date = now.addingTimeInterval(ControlNotes.lifetime)
        return [noted, after]
    }
}

extension DeckEntry.Tile {
    init(_ tile: Snapshot.Tile, of pc: Snapshot.PC) {
        let entity = DeckTileEntity(tile, of: pc)
        self.init(id: entity.id, label: entity.label, symbol: entity.icon)
    }
}

/// Room for tiles in each size.
extension WidgetFamily {
    var tileRoom: Int {
        switch self {
        case .systemSmall: 4
        case .systemMedium: 8
        case .systemLarge: 16
        default: 1
        }
    }
}
