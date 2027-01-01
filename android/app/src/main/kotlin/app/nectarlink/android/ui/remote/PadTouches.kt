// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import androidx.compose.ui.geometry.Offset

/** A second tap on a stick within this long clicks it (L3/R3) while the thumb stays down. */
private const val STICK_CLICK_MS = 300L

/** The first tap lifts again within this long: a longer touch was a push, or a rest. */
private const val STICK_TAP_MS = 200L

/**
 * What the fingers on the on-screen pad hold, for one [layout]. Each finger works on its own:
 * it keeps the control it landed on until it lifts. With [partway] a trigger is pressed as far as
 * its finger slid down, without it fully at once.
 */
internal class PadTouches(private val layout: PadLayout, var partway: Boolean = false) {
    /** What one finger is doing. */
    private sealed interface Touch {
        class Button(val bit: Int) : Touch
        class Trigger(val left: Boolean, val from: Float, var pull: Int) : Touch
        class Face(val from: Offset, var bits: Int) : Touch {
            var slid = false
        }
        class Dpad(var bits: Int) : Touch
        class Stick(val left: Boolean, val origin: Offset, val since: Long, val clicked: Boolean) : Touch {
            var at: Offset = origin

            /** It went further than a tap does. */
            var moved = false
        }
    }

    private val touches = HashMap<Long, Touch>()

    /** Per stick (left is true), when and where it was last tapped, for a click by tapping twice. */
    private val lastTap = HashMap<Boolean, Pair<Long, Offset>>()

    fun down(id: Long, at: Offset, now: Long) {
        press(at, now)?.let { touches[id] = it }
    }

    fun move(id: Long, at: Offset) {
        when (val t = touches[id]) {
            is Touch.Stick -> {
                t.at = at
                if ((at - t.origin).getDistance() >= layout.tapSlop) t.moved = true
            }
            is Touch.Trigger -> t.pull = pull(at.y - t.from)
            is Touch.Face -> {
                if ((at - t.from).getDistance() >= layout.faceSlop) t.slid = true
                t.bits = layout.facesAt(at, t.slid)
            }
            is Touch.Dpad -> t.bits = layout.dpadAt(at)
            is Touch.Button, null -> {}
        }
    }

    fun up(id: Long, at: Offset, now: Long) {
        val t = touches[id]
        move(id, at)
        touches.remove(id)
        if (t !is Touch.Stick) return
        // Only a tap can be the first of two: quick swipes, one after the other, click nothing.
        // And the second of two starts no new pair.
        val tap = !t.clicked && !t.moved && now - t.since < STICK_TAP_MS
        if (tap) lastTap[t.left] = now to at else lastTap.remove(t.left)
    }

    /** Lets go of everything; a finger still down does nothing until it lands again. */
    fun clear() = touches.clear()

    /** Where the thumb on a stick landed, or null with none there. */
    fun stickOrigin(left: Boolean): Offset? {
        for (t in touches.values) if (t is Touch.Stick && t.left == left) return t.origin
        return null
    }

    /** The controller as the fingers hold it now. */
    fun snapshot(): PadSnapshot {
        var buttons = 0
        var lt = 0
        var rt = 0
        var lx = 0
        var ly = 0
        var rx = 0
        var ry = 0
        for (t in touches.values) {
            when (t) {
                is Touch.Button -> buttons = buttons or t.bit
                is Touch.Trigger -> if (t.left) lt = maxOf(lt, t.pull) else rt = maxOf(rt, t.pull)
                is Touch.Face -> buttons = buttons or t.bits
                is Touch.Dpad -> buttons = buttons or t.bits
                is Touch.Stick -> {
                    val (x, y) = layout.stickAt(t.origin, t.at, t.left)
                    if (t.left) {
                        lx = x
                        ly = y
                        if (t.clicked) buttons = buttons or PadSnapshot.LTHUMB
                    } else {
                        rx = x
                        ry = y
                        if (t.clicked) buttons = buttons or PadSnapshot.RTHUMB
                    }
                }
            }
        }
        return PadSnapshot(buttons, lt, rt, lx, ly, rx, ry)
    }

    private fun press(at: Offset, now: Long): Touch? = when (val control = layout.controlAt(at)) {
        null -> null
        is PadControl.Button -> Touch.Button(control.bit)
        PadControl.LeftTrigger -> Touch.Trigger(left = true, at.y, pull(0f))
        PadControl.RightTrigger -> Touch.Trigger(left = false, at.y, pull(0f))
        PadControl.Dpad -> Touch.Dpad(layout.dpadAt(at))
        PadControl.Faces -> Touch.Face(at, layout.facesAt(at, slid = false))
        PadControl.LeftStick -> stick(left = true, at, now)
        PadControl.RightStick -> stick(left = false, at, now)
    }

    private fun stick(left: Boolean, at: Offset, now: Long): Touch? {
        // A thumb has it already: a finger that just missed a button doesn't take it away.
        if (stickOrigin(left) != null) return null
        val clicked = lastTap[left]?.let { (time, where) ->
            now - time <= STICK_CLICK_MS && (where - at).getDistance() <= layout.stickRadius
        } == true
        return Touch.Stick(left, at, now, clicked)
    }

    private fun pull(slid: Float): Int = if (partway) GamepadMath.trigger(slid, layout.triggerTravel) else 255
}
