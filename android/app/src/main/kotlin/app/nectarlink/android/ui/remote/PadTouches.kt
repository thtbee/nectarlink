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
 * it keeps the control it landed on until it lifts.
 */
internal class PadTouches(private val layout: PadLayout) {
    /** What one finger is doing. */
    private sealed interface Touch {
        class Button(val button: PadButton) : Touch
        class Face(var bit: Int) : Touch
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
                if ((at - t.origin).getDistance() > layout.tapSlop) t.moved = true
            }
            // Slide from one face button to the next.
            is Touch.Face -> t.bit = if (layout.inFaces(at)) layout.nearestFace(at) else 0
            is Touch.Dpad -> t.bits = if (layout.inDpad(at)) dpadBits(at) else 0
            is Touch.Button, null -> {}
        }
    }

    fun up(id: Long, at: Offset, now: Long) {
        val t = touches[id]
        move(id, at)
        touches.remove(id)
        if (t !is Touch.Stick) return
        // Only a tap can be the first of two: quick swipes, one after the other, click nothing.
        if (!t.moved && now - t.since < STICK_TAP_MS) lastTap[t.left] = now to at else lastTap.remove(t.left)
    }

    /** Lets go of everything; a finger still down does nothing until it lands again. */
    fun clear() = touches.clear()

    /** Where the thumb on a stick landed, or null with none there. */
    fun stickOrigin(left: Boolean): Offset? =
        touches.values.firstNotNullOfOrNull { t -> (t as? Touch.Stick)?.takeIf { it.left == left }?.origin }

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
                is Touch.Button -> when (val b = t.button) {
                    is PadButton.Bit -> buttons = buttons or b.bit
                    PadButton.LeftTrigger -> lt = 255
                    PadButton.RightTrigger -> rt = 255
                }
                is Touch.Face -> buttons = buttons or t.bit
                is Touch.Dpad -> buttons = buttons or t.bits
                is Touch.Stick -> {
                    val (x, y) = GamepadMath.stick(t.at.x - t.origin.x, t.at.y - t.origin.y, layout.stickRadius)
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

    private fun press(at: Offset, now: Long): Touch? {
        layout.buttonAt(at)?.let { return Touch.Button(it) }
        if (layout.inDpad(at)) return Touch.Dpad(dpadBits(at))
        if (layout.inFaces(at)) return Touch.Face(layout.nearestFace(at))
        // Anywhere else on a side moves that side's stick, from where the thumb lands.
        val left = at.x < layout.w / 2f
        // A thumb has it already: a finger that just missed a button doesn't take it away.
        if (stickOrigin(left) != null) return null
        val clicked = lastTap[left]?.let { (time, where) ->
            now - time <= STICK_CLICK_MS && (where - at).getDistance() <= layout.stickRadius
        } == true
        return Touch.Stick(left, at, now, clicked)
    }

    private fun dpadBits(at: Offset): Int =
        GamepadMath.dpad(at.x - layout.dpad.x, at.y - layout.dpad.y, layout.dpadRadius * 0.25f)
}
