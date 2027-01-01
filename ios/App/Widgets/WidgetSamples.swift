// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import Foundation
import NectarlinkDesign
import NectarlinkShared

/// The names iOS knows the widgets by. Never change one: widgets people have would go blank.
enum WidgetKinds {
    static let pc = "app.nectarlink.widget.pc"
    static let deck = "app.nectarlink.widget.deck"
}

/// What the widget gallery shows of a widget before there's a PC.
enum WidgetSamples {
    static let snapshot = Snapshot(
        writtenMs: Int64((Date.now.timeIntervalSince1970 - 5 * 60) * 1000), connectedOnce: true, selected: "sample",
        pcs: [
            Snapshot.PC(
                id: "sample", name: "Studio PC", os: "windows", link: .connected, canWake: true,
                deck: [
                    ("Play", "play"), ("Mute", "volume_off"), ("Lock", "lock"), ("Desktop", "desktop"),
                    ("Next", "skip_next"), ("Louder", "volume_up"), ("Quieter", "volume_down"), ("Screenshot", "screenshot"),
                ].enumerated().map { Snapshot.Tile(id: "\($0)", label: $1.0, icon: $1.1, page: "") }
            ),
        ]
    )

    static var pc: PCEntry { PCEntry.timeline(snapshot, chosen: nil, note: nil, now: .now)[0] }
    static func deck(_ room: Int) -> DeckEntry { DeckEntry.timeline(snapshot, chosen: [], room: room, note: nil, now: .now)[0] }
}

extension AppGroup {
    static let appearanceKey = "appearance"

    /// The look the user chose, as the app left it.
    static func appearance(in defaults: UserDefaults? = UserDefaults(suiteName: identifier)) -> NLAppearance {
        defaults?.data(forKey: appearanceKey).flatMap { try? JSONDecoder().decode(NLAppearance.self, from: $0) } ?? NLAppearance()
    }
}
