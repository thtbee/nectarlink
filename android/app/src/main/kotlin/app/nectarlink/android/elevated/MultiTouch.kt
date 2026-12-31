// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent

/**
 * The PC's fingers on each display, as Android wants them injected (#739):
 * one gesture however many are down. The first finger down is
 * `ACTION_DOWN`, more are `ACTION_POINTER_DOWN` with their index, every move
 * carries every finger, one of several lifting is `ACTION_POINTER_UP` and
 * the last `ACTION_UP`, all with the gesture's down time.
 *
 * No timer lifts a finger that hears nothing: a key held on the PC sends
 * nothing while it's held. Fingers lift when the PC lifts them, when the
 * mirroring ends ([liftAll] for its display) and when the app's connection
 * to the helper closes ([liftAll] everywhere).
 *
 * Plain data in and out: [InputServer] turns each [Step] into a
 * `MotionEvent`.
 */
internal class MultiTouch {
    data class Finger(val id: Int, val x: Float, val y: Float)

    /**
     * One event to inject: [action] with the finger's index already shifted
     * in, and every finger down in it (the one lifting included), in id order.
     */
    data class Step(val action: Int, val fingers: List<Finger>, val downTime: Long) {
        val actionMasked: Int get() = action and MotionEvent.ACTION_MASK
        val actionIndex: Int
            get() = (action and MotionEvent.ACTION_POINTER_INDEX_MASK) shr MotionEvent.ACTION_POINTER_INDEX_SHIFT
    }

    /** A line's finger: `MT <id> D|M|U x y`, or the first finger's `D|M|U x y`. */
    data class Line(val id: Int, val action: Char, val x: Float, val y: Float)

    private class Gesture(var downTime: Long) {
        val fingers = java.util.TreeMap<Int, Finger>()
    }

    private val displays = HashMap<Int, Gesture>()

    /** What [line] on [display] injects, at [now] (uptime milliseconds). */
    @Synchronized
    fun handle(display: Int, line: Line, now: Long): List<Step> = when (line.action) {
        DOWN -> down(display, line.id, line.x, line.y, now)
        MOVE -> listOfNotNull(move(display, line.id, line.x, line.y))
        else -> listOfNotNull(up(display, line.id, line.x, line.y))
    }

    /** Whether a finger is down on [display]. */
    @Synchronized
    fun anyDown(display: Int): Boolean = displays[display]?.fingers?.isNotEmpty() == true

    /**
     * Lifts every finger on [display], or on every display when it's null,
     * the last one down first. Each step comes with its display.
     */
    @Synchronized
    fun liftAll(display: Int?): List<Pair<Int, Step>> {
        val which = if (display == null) displays.keys.sorted() else listOf(display)
        return which.flatMap { d ->
            val down = displays[d]?.fingers?.values?.reversed().orEmpty()
            down.mapNotNull { f -> up(d, f.id, f.x, f.y)?.let { d to it } }
        }
    }

    private fun down(display: Int, id: Int, x: Float, y: Float, now: Long): List<Step> {
        // Pressed again without being lifted: a new press, so lift it first.
        val lifted = if (displays[display]?.fingers?.containsKey(id) == true) listOfNotNull(up(display, id, x, y)) else emptyList()
        val gesture = displays.getOrPut(display) { Gesture(now) }
        if (gesture.fingers.isEmpty()) gesture.downTime = now
        gesture.fingers[id] = Finger(id, x, y)
        val fingers = gesture.fingers.values.toList()
        val action = if (fingers.size == 1) {
            MotionEvent.ACTION_DOWN
        } else {
            MotionEvent.ACTION_POINTER_DOWN or (fingers.indexOfFirst { it.id == id } shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        }
        return lifted + Step(action, fingers, gesture.downTime)
    }

    private fun move(display: Int, id: Int, x: Float, y: Float): Step? {
        val gesture = displays[display] ?: return null
        if (!gesture.fingers.containsKey(id)) return null
        gesture.fingers[id] = Finger(id, x, y)
        return Step(MotionEvent.ACTION_MOVE, gesture.fingers.values.toList(), gesture.downTime)
    }

    private fun up(display: Int, id: Int, x: Float, y: Float): Step? {
        val gesture = displays[display] ?: return null
        if (!gesture.fingers.containsKey(id)) return null
        gesture.fingers[id] = Finger(id, x, y)
        val fingers = gesture.fingers.values.toList()
        val action = if (fingers.size == 1) {
            MotionEvent.ACTION_UP
        } else {
            MotionEvent.ACTION_POINTER_UP or (fingers.indexOfFirst { it.id == id } shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)
        }
        gesture.fingers.remove(id)
        if (gesture.fingers.isEmpty()) displays.remove(display)
        return Step(action, fingers, gesture.downTime)
    }

    companion object {
        const val DOWN = 'D'
        const val MOVE = 'M'
        const val UP = 'U'

        /** The highest finger the PC may name (`mirror.touch.multi`): ten in all. */
        const val MAX_FINGER = 9

        /** `MT`'s arguments (`<id> D|M|U x y`), or null for a line this can't take. */
        fun parse(rest: String): Line? {
            val parts = rest.split(' ')
            if (parts.size != 4) return null
            val id = parts[0].toIntOrNull()?.takeIf { it in 0..MAX_FINGER } ?: return null
            return first(parts[1], parts[2], parts[3])?.copy(id = id)
        }

        /** The first finger's `D|M|U x y` (no id), or null. */
        fun parseFirst(action: String, rest: String): Line? {
            val parts = rest.split(' ')
            if (parts.size != 2) return null
            return first(action, parts[0], parts[1])
        }

        private fun first(action: String, x: String, y: String): Line? {
            val a = action.singleOrNull()?.takeIf { it == DOWN || it == MOVE || it == UP } ?: return null
            val fx = x.toFloatOrNull()?.takeIf { it.isFinite() } ?: return null
            val fy = y.toFloatOrNull()?.takeIf { it.isFinite() } ?: return null
            return Line(0, a, fx, fy)
        }
    }
}
