// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import AppIntents
import NectarlinkShared

/// A paired PC, to pick in Shortcuts, by Siri or when setting up a Control. Read from the
/// snapshot, so it works in the widget extension too, and with the app closed.
struct PCEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent.pc", defaultValue: "PC"))
    static let defaultQuery = PCQuery()

    let id: String
    let name: String

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(name)", image: .init(systemName: "desktopcomputer"))
    }

    init(_ pc: Snapshot.PC) {
        self.init(id: pc.id, name: pc.name)
    }

    init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

struct PCQuery: EntityStringQuery {
    func entities(for ids: [String]) async throws -> [PCEntity] {
        Self.pcs().filter { ids.contains($0.id) }.map(PCEntity.init)
    }

    func entities(matching text: String) async throws -> [PCEntity] {
        Self.pcs().filter { $0.name.localizedStandardContains(text) }.map(PCEntity.init)
    }

    func suggestedEntities() async throws -> [PCEntity] {
        Self.pcs().map(PCEntity.init)
    }

    /// The PC in use, so nobody with one PC is ever asked.
    func defaultResult() async -> PCEntity? {
        Snapshot.read()?.selectedPC.map(PCEntity.init)
    }

    private static func pcs() -> [Snapshot.PC] {
        Snapshot.read()?.pcs ?? []
    }
}

/// One tile of one PC's Deck.
struct DeckTileEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: LocalizedStringResource("intent.tile", defaultValue: "Deck tile"))
    static let defaultQuery = DeckTileQuery()

    /// `<PC>/<tile>`: tiles of two PCs can have the same ID.
    let id: String
    let label: String
    let place: String
    let icon: String

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(label)", subtitle: "\(place)", image: .init(systemName: icon))
    }

    init(_ tile: Snapshot.Tile, of pc: Snapshot.PC) {
        id = "\(pc.id)/\(tile.id)"
        label = tile.label
        place = tile.page.isEmpty ? pc.name : "\(pc.name), \(tile.page)"
        icon = DeckSymbol.name(for: tile.icon)
    }

    /// A tile a widget has, to press it.
    init(_ tile: DeckEntry.Tile) {
        id = tile.id
        label = tile.label
        place = ""
        icon = tile.symbol
    }

    /// The PC and the tile an ID stands for.
    static func parts(of id: String) -> (pc: String, tile: String)? {
        guard let slash = id.firstIndex(of: "/") else { return nil }
        let pc = String(id[..<slash]), tile = String(id[id.index(after: slash)...])
        return pc.isEmpty || tile.isEmpty ? nil : (pc, tile)
    }
}

struct DeckTileQuery: EntityStringQuery {
    func entities(for ids: [String]) async throws -> [DeckTileEntity] {
        Self.tiles().filter { ids.contains($0.id) }
    }

    func entities(matching text: String) async throws -> [DeckTileEntity] {
        Self.tiles().filter { $0.label.localizedStandardContains(text) }
    }

    func suggestedEntities() async throws -> [DeckTileEntity] {
        Self.tiles()
    }

    private static func tiles() -> [DeckTileEntity] {
        (Snapshot.read()?.pcs ?? []).flatMap { pc in pc.deck.map { DeckTileEntity($0, of: pc) } }
    }
}

/// Apple's symbol for each of the Deck's icons (`docs/protocol/deck.md`).
enum DeckSymbol {
    static func name(for icon: String) -> String {
        symbols[icon] ?? "square.grid.2x2"
    }

    private static let symbols: [String: String] = [
        "play": "play.fill", "pause": "pause.fill", "skip_next": "forward.end.fill", "skip_previous": "backward.end.fill",
        "volume_up": "speaker.plus", "volume_down": "speaker.minus", "volume_off": "speaker.slash",
        "mic": "mic", "mic_off": "mic.slash", "lock": "lock", "desktop": "menubar.dock.rectangle",
        "switch_window": "macwindow.on.rectangle", "screenshot": "camera.viewfinder", "shortcut": "command", "globe": "globe",
        "text": "text.alignleft", "app": "app.dashed", "terminal": "terminal", "sparkle": "sparkles", "star": "star",
        "power": "power", "restart": "arrow.trianglehead.clockwise", "bolt": "bolt", "toggle": "switch.2",
        "zoom_in": "plus.magnifyingglass", "zoom_out": "minus.magnifyingglass", "magnifier_off": "1.magnifyingglass",
    ]
}
