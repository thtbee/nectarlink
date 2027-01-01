// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import app.nectarlink.core.MediaPlayer

/**
 * Keeps a PC's own music from going back to it as the phone's (#1909).
 *
 * A music app that runs on both can show on the phone what its other half
 * plays on the PC, and control it from there. Android calls such a player
 * remote. Shared like the phone's own, the PC would have the same music
 * twice, with the second one's buttons going through the phone and back.
 *
 * So a remote player with the title of something a PC plays itself stays
 * here. One that plays on a TV or a speaker is shared as before, and so is
 * everything that plays on the phone.
 */
internal class PcStandIns(
    private val now: () -> Long,
    /** Runs a task after some milliseconds. */
    private val later: (Long, () -> Unit) -> Unit,
    private val share: (List<MediaPlayer>) -> Unit,
) {
    private var players: List<MediaPlayer> = emptyList()
    private var remote: Set<String> = emptySet()
    private var pcTitles: Set<String> = emptySet()

    /** When each player held back last had a PC's title, by its ID. */
    private val matchedAt = mutableMapOf<String, Long>()
    private var sharedIds: List<String> = emptyList()
    private var checking = false

    /** What plays on the phone changed; [remote] are the IDs of the players whose sound is elsewhere. */
    @Synchronized
    fun phone(players: List<MediaPlayer>, remote: Set<String>) {
        mark()
        this.players = players
        this.remote = remote
        send(mine())
    }

    /** What the PCs play changed. */
    @Synchronized
    fun pcs(players: List<MediaPlayer>) {
        val titles = players.mapNotNull { it.key() }.toSet()
        if (titles == pcTitles) return
        mark()
        pcTitles = titles
        again()
    }

    /** Shares again if other players are the phone's now. */
    private fun again() {
        val mine = mine()
        if (mine.map { it.id } != sharedIds) send(mine)
    }

    private fun send(mine: List<MediaPlayer>) {
        sharedIds = mine.map { it.id }
        share(mine)
    }

    /** Notes which players have a PC's title right now. */
    private fun mark() {
        val at = now()
        for (player in players) {
            if (player.id in remote && player.key() in pcTitles) matchedAt[player.id] = at
        }
    }

    private fun mine(): List<MediaPlayer> {
        mark()
        val at = now()
        matchedAt.keys.retainAll { id -> id in remote && players.any { it.id == id } }
        val mine = players.filterNot { player ->
            // The next track's title doesn't come from both at once.
            val matched = matchedAt[player.id] ?: return@filterNot false
            at - matched < SETTLE_MS
        }
        // Held back only for a moment more: looked at again when that's over.
        if (!checking && (players - mine.toSet()).any { it.key() !in pcTitles }) {
            checking = true
            later(SETTLE_MS) { check() }
        }
        return mine
    }

    @Synchronized
    private fun check() {
        checking = false
        again()
    }

    private fun MediaPlayer.key(): String? = title?.trim()?.lowercase()?.takeIf { it.isNotEmpty() }

    internal companion object {
        /** How long a player stays held back after its title was last a PC's. */
        const val SETTLE_MS = 3_000L
    }
}
