// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.phonescreen

import app.nectarlink.core.TouchPhase

/**
 * The fingers on the picture, as the shown phone gets them: each keeps one number (0 to 9) from
 * down to up, in fractions of the screen. Moves are merged to one per finger every [MOVE_GAP_MS],
 * as each is a message of its own; a finger that lifts says where first, so nothing ends early.
 */
internal class ViewerFingers(
    /** Whether the phone holds several fingers; otherwise only the first one goes. */
    private val several: Boolean,
    private val send: (phase: TouchPhase, finger: Int, x: Float, y: Float) -> Unit,
) {
    private class Finger(val number: Int, var x: Float, var y: Float) {
        var moved = false
    }

    private val down = LinkedHashMap<Long, Finger>()
    private var lastMoves = Long.MIN_VALUE

    /** Whether a move waits for its turn. */
    val waiting: Boolean get() = down.values.any { it.moved }

    fun down(id: Long, x: Float, y: Float) {
        if (id in down) return
        val number = (0 until if (several) MAX_FINGERS else 1).firstOrNull { n -> down.values.none { it.number == n } } ?: return
        // Where the others are before this one comes down.
        flush()
        down[id] = Finger(number, x, y)
        send(TouchPhase.DOWN, number, x, y)
    }

    fun move(id: Long, x: Float, y: Float) {
        val finger = down[id] ?: return
        if (finger.x == x && finger.y == y) return
        finger.x = x
        finger.y = y
        finger.moved = true
    }

    /** Sends the moves that wait, if it's time. */
    fun tick(nowMs: Long) {
        if (waiting && (lastMoves == Long.MIN_VALUE || nowMs - lastMoves >= MOVE_GAP_MS)) {
            lastMoves = nowMs
            flush()
        }
    }

    fun up(id: Long, x: Float, y: Float) {
        val finger = down[id] ?: return
        move(id, x, y)
        flush()
        down.remove(id)
        send(TouchPhase.UP, finger.number, finger.x, finger.y)
    }

    /** Lifts every finger: the system took the touch, or the picture went. */
    fun liftAll() {
        flush()
        down.values.forEach { send(TouchPhase.UP, it.number, it.x, it.y) }
        down.clear()
    }

    private fun flush() {
        for (finger in down.values) {
            if (!finger.moved) continue
            finger.moved = false
            send(TouchPhase.MOVE, finger.number, finger.x, finger.y)
        }
    }

    companion object {
        /** Ten fingers at this pace stay under what the shown phone takes in a second. */
        const val MOVE_GAP_MS = 16L
        const val MAX_FINGERS = 10
    }
}
