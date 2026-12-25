// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md

import Foundation
import NectarlinkCore

/// Where a track is now, going on from what the PC said last.
struct TrackPosition: Equatable {
    var base: TimeInterval
    var duration: TimeInterval
    var isPlaying: Bool
    var saidAt: Date

    init?(_ player: MediaPlayer, saidAt: Date) {
        guard let duration = player.duration, duration > 0 else { return nil }
        self.duration = TimeInterval(duration) / 1000
        base = TimeInterval(player.position ?? 0) / 1000
        isPlaying = player.playing
        self.saidAt = saidAt
    }

    func at(_ now: Date) -> TimeInterval {
        min(max(base + (isPlaying ? max(0, now.timeIntervalSince(saidAt)) : 0), 0), duration)
    }
}

/// A card for each player on a PC.
enum PlayerCards {
    struct Card: Identifiable, Equatable {
        let id: String
        let player: MediaPlayer
    }

    /// A PC may give two windows of one player the same ID: a repeat gets a number, so each keeps
    /// its own card.
    static func unique(_ players: [MediaPlayer]) -> [Card] {
        var used: Set<String> = []
        let named = players.map { player -> Card in
            var key = player.id
            var number = 1
            while !used.insert(key).inserted {
                number += 1
                key = "\(player.id)#\(number)"
            }
            return Card(id: key, player: player)
        }
        return named.filter(\.player.playing) + named.filter { !$0.player.playing }
    }
}
