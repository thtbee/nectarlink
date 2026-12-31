// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.view.MotionEvent

/**
 * The PC's mouse on each display, as the events Android makes of a mouse
 * plugged into it (#1856): hovering while no button is down, one press from the
 * first button down to the last one up, and each button on its own inside it.
 * The order is that of Android's `CursorInputMapper`; leaving the windows it
 * hovered over as a button goes down is up to Android, as it is there.
 *
 * Every [Line] is the whole mouse, so whatever was missed is made up by the next.
 * Plain data in and out: [InputServer] turns each [Step] into a `MotionEvent`.
 */
internal class MouseEvents {
    /** Where the mouse is, the [buttons] held, the wheel's notches (right and down), and whether it left ([away]). */
    data class Line(val x: Float, val y: Float, val buttons: Int, val dx: Float, val dy: Float, val away: Boolean)

    /** One event to inject: [buttonState] is held during it, and [actionButton] went down or came up with it. */
    data class Step(
        val action: Int,
        val x: Float,
        val y: Float,
        val buttonState: Int,
        val downTime: Long,
        val actionButton: Int = 0,
        val dx: Float = 0f,
        val dy: Float = 0f,
    )

    private class Mouse(val x: Float, val y: Float, val buttons: Int, val downTime: Long)

    private val displays = HashMap<Int, Mouse>()

    /** Whether a button is down on [display]. */
    @Synchronized
    fun anyDown(display: Int): Boolean = (displays[display]?.buttons ?: 0) != 0

    /** What [line] on [display] injects, at [now] (uptime milliseconds). */
    @Synchronized
    fun handle(display: Int, line: Line, now: Long): List<Step> = buildList {
        val before = displays[display]
        val was = before?.buttons ?: 0
        val moved = before == null || before.x != line.x || before.y != line.y
        val downTime = if (was != 0 && before != null) before.downTime else now
        fun step(action: Int, state: Int, button: Int = 0, dx: Float = 0f, dy: Float = 0f) =
            add(Step(action, line.x, line.y, state, downTime, button, dx, dy))

        var held = was
        for (button in BUTTONS) {
            if (was and button != 0 && line.buttons and button == 0) {
                held = held and button.inv()
                step(MotionEvent.ACTION_BUTTON_RELEASE, held, button)
            }
        }
        when {
            was == 0 && line.buttons != 0 -> step(MotionEvent.ACTION_DOWN, line.buttons)
            was != 0 && line.buttons == 0 -> {
                step(MotionEvent.ACTION_UP, 0)
                // It hovers from here on.
                if (!line.away) step(MotionEvent.ACTION_HOVER_MOVE, 0)
            }
            line.buttons != 0 -> if (moved) step(MotionEvent.ACTION_MOVE, held)
            !line.away -> if (moved) step(MotionEvent.ACTION_HOVER_MOVE, 0)
            before != null -> step(MotionEvent.ACTION_HOVER_EXIT, 0)
        }
        for (button in BUTTONS) {
            if (was and button == 0 && line.buttons and button != 0) {
                held = held or button
                step(MotionEvent.ACTION_BUTTON_PRESS, held, button)
            }
        }
        if (line.dx != 0f || line.dy != 0f) step(MotionEvent.ACTION_SCROLL, line.buttons, dx = line.dx, dy = line.dy)
        if (line.away) {
            displays.remove(display)
        } else {
            displays[display] = Mouse(line.x, line.y, line.buttons, downTime)
        }
    }

    /**
     * The mouse is gone from [display], or from every display when it's null: its buttons come
     * up where it was, and nothing is under it. Each step comes with its display.
     */
    @Synchronized
    fun leave(display: Int?, now: Long): List<Pair<Int, Step>> {
        val which = if (display == null) displays.keys.sorted() else listOf(display)
        return which.flatMap { d ->
            val mouse = displays[d] ?: return@flatMap emptyList()
            handle(d, Line(mouse.x, mouse.y, 0, 0f, 0f, away = true), now).map { d to it }
        }
    }

    companion object {
        /** The line's name: `MB x y buttons dx dy away`. */
        const val NAME = "MB"

        /** Left, right and middle: Android's own bits for them. */
        private val BUTTONS = intArrayOf(
            MotionEvent.BUTTON_PRIMARY,
            MotionEvent.BUTTON_SECONDARY,
            MotionEvent.BUTTON_TERTIARY,
        )

        fun line(line: Line): String =
            "$NAME ${line.x} ${line.y} ${line.buttons} ${line.dx} ${line.dy} ${if (line.away) 1 else 0}"

        /** What comes after [NAME], or null for a line this can't take. */
        fun parse(rest: String): Line? {
            val parts = rest.split(' ')
            if (parts.size != 6) return null
            fun number(at: Int) = parts[at].toFloatOrNull()?.takeIf { it.isFinite() }
            return Line(
                x = number(0) ?: return null,
                y = number(1) ?: return null,
                buttons = parts[2].toIntOrNull()?.takeIf { it in 0..7 } ?: return null,
                dx = number(3) ?: return null,
                dy = number(4) ?: return null,
                away = parts[5] == "1",
            )
        }
    }
}
