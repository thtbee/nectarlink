// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

/// What a PC offers to play here (Play on phone): streamed as it plays there, or a video file this
/// iPhone reads from it.
struct WatchOffer: Hashable, Identifiable, Sendable {
    var pc: String
    var pcName: String
    /// The PC's name for the player it comes from.
    var player: String
    var title: String?
    var file: WatchFileOffer?

    var id: String { "watch:\(pc):\(player)" }

    var shownTitle: String {
        if let title, !title.isEmpty { return title }
        return file?.name ?? String(localized: "watch.untitled", defaultValue: "What's playing on your PC")
    }

    /// Formats Apple's player knows. The rest is streamed: the PC plays them.
    var playsHere: Bool {
        guard let file, file.size > 0, let dot = file.name.lastIndex(of: ".") else { return false }
        return ["mp4", "m4v", "mov", "3gp", "3g2"].contains(file.name[file.name.index(after: dot)...].lowercased())
    }
}
