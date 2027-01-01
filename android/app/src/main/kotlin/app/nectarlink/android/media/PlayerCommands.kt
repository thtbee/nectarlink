// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.media

import app.nectarlink.core.MediaAction
import kotlin.math.abs

/**
 * Sends commands to this phone's players, by the way each one listens to (#1842).
 *
 * A player's session takes commands as its controls or as a headset's media
 * keys. An app can drop the controls of apps it doesn't know without a word
 * (Media3 leaves that to the app), and still take the keys. So the controls
 * go first, and a player that shows nothing of them gets keys:
 *
 * - Play and pause go again as a key after [REACT_MS]. Both say what should
 *   be, so a player that was only slow ends up the same. Not for a player
 *   whose sound is on another device: its answer has to come back from there,
 *   and some take a second play that gets there as a pause (#1909). It's
 *   treated like a skip.
 * - Next and previous are never sent again, since a slow player would skip
 *   twice. The next press goes as a key instead.
 * - Seeking has no key, so it only ever goes to the controls.
 *
 * What a player reacted to is kept for its app while NectarLink runs. Keys go
 * to the player's own session, so no other player can get them.
 */
internal class PlayerCommands(
    /** Runs a task after some milliseconds. */
    private val later: (Long, () -> Unit) -> Unit,
) {
    /** A player's session. */
    interface Player {
        /** Its app's package. */
        val app: String

        /** Whether its sound is on another device (a TV, a speaker, a PC). */
        val remote: Boolean

        /** What it shows now, or null when it shows no state; what it plays only [withTrack]. */
        fun now(withTrack: Boolean): Seen?

        fun control(action: MediaAction, position: Long?)

        /** Presses the media key for [action], which isn't a seek. */
        fun key(action: MediaAction)
    }

    data class Seen(
        val playing: Boolean,
        /** `PlaybackState.getState`. */
        val state: Int,
        val track: String?,
        val queueItem: Long,
        val positionMs: Long,
        val speed: Float,
        /** `SystemClock.elapsedRealtime` when this was so. */
        val atMs: Long,
    )

    private enum class Way { CONTROLS, KEYS }

    private class Waiting(
        val player: Player,
        val action: MediaAction,
        val before: Seen,
        val way: Way,
        /** Whether the other way was tried before this one. */
        val again: Boolean,
        /** Sent once only: the next press goes the other way instead. */
        val once: Boolean,
    )

    /** Commands whose player hasn't reacted yet, by session. */
    private val waiting = mutableMapOf<Any, Waiting>()

    /** What each app's players reacted to last. */
    private val known = mutableMapOf<String, Way>()

    /** Apps that ignored what's sent only once by the controls: the next goes as a key. */
    private val nextByKey = mutableSetOf<String>()

    /** Sends [action] to [player], whose session is [session]. */
    @Synchronized
    fun send(session: Any, player: Player, action: MediaAction, position: Long? = null) {
        val last = waiting[session]
        if (action == MediaAction.SEEK) {
            // It moves the position, which would look like an answer to a skip.
            if (last != null && last.action.isSkip) waiting.remove(session)
            player.control(action, position)
            return
        }
        // Pressed again before the player reacted: that goes the same way, and
        // the first press's time still counts, or quick presses would keep it
        // from ever running out.
        val pending = last?.takeIf { it.action == action }
        val way = pending?.way ?: known[player.app]
            ?: if (player.app in nextByKey && (action.isSkip || player.remote)) Way.KEYS else Way.CONTROLS
        if (pending == null) {
            waiting.remove(session)
            val before = player.now(withTrack = action.isSkip)
            if (before != null && !action.isSoAlready(before)) {
                val once = action.isSkip || player.remote
                await(session, Waiting(player, action, before, way, again = false, once))
            }
        }
        player.send(action, way)
    }

    /** What the player with [session] shows may have changed. */
    @Synchronized
    fun changed(session: Any) {
        val command = waiting[session] ?: return
        if (command.reacted()) learn(session, command)
    }

    /** Leaves alone what still waits for a player to react. */
    @Synchronized
    fun stop() = waiting.clear()

    private fun await(session: Any, command: Waiting) {
        waiting[session] = command
        later(REACT_MS) { timeUp(session, command) }
    }

    @Synchronized
    private fun timeUp(session: Any, command: Waiting) {
        if (waiting[session] !== command) return
        if (command.reacted()) {
            learn(session, command)
            return
        }
        waiting.remove(session)
        val app = command.player.app
        // A player with nothing to skip to shows nothing either, so a skip
        // takes back nothing that's known.
        if (!command.action.isSkip) known.remove(app)
        if (command.once) {
            if (app !in known && !nextByKey.remove(app) && command.way == Way.CONTROLS) nextByKey.add(app)
            return
        }
        if (command.again) return
        val other = if (command.way == Way.CONTROLS) Way.KEYS else Way.CONTROLS
        await(session, Waiting(command.player, command.action, command.before, other, again = true, once = false))
        runCatching { command.player.send(command.action, other) }
    }

    private fun learn(session: Any, command: Waiting) {
        waiting.remove(session)
        known[command.player.app] = command.way
        nextByKey.remove(command.player.app)
    }

    private fun Player.send(action: MediaAction, way: Way) = when (way) {
        Way.CONTROLS -> control(action, null)
        Way.KEYS -> key(action)
    }

    private fun Waiting.reacted(): Boolean {
        val now = player.now(withTrack = action.isSkip) ?: return false
        if (!action.isSkip) return now.playing != before.playing
        val moved = if (before.playing) ((now.atMs - before.atMs) * before.speed).toLong() else 0L
        return now.state != before.state ||
            now.track != before.track ||
            now.queueItem != before.queueItem ||
            abs(now.positionMs - before.positionMs - moved) >= JUMP_MS
    }

    private val MediaAction.isSkip get() = this == MediaAction.NEXT || this == MediaAction.PREVIOUS

    private fun MediaAction.isSoAlready(seen: Seen) = when (this) {
        MediaAction.PLAY -> seen.playing
        MediaAction.PAUSE -> !seen.playing
        else -> false
    }

    companion object {
        /** How long a player has to show that it took a command. */
        const val REACT_MS = 1_500L

        /** A position this far from where playing would have brought it is a jump. */
        const val JUMP_MS = 1_500L
    }
}
