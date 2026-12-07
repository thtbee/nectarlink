// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.ui.desk

import kotlin.math.PI
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin

/**
 * Burn-in protection (#1219): everything lit on Desk clock moves together,
 * once a minute, along a 16-step figure eight, up to [X_DP] sideways and
 * [Y_DP] up and down, so no pixel shows the same thing all night.
 */
internal object DeskDrift {
    const val STEPS = 16
    const val X_DP = 14
    const val Y_DP = 12

    /** The offset in dp for minute [step] (any number; the path repeats every [STEPS]). */
    fun offset(step: Long): Pair<Int, Int> {
        val a = Math.floorMod(step, STEPS.toLong()) * PI / (STEPS / 2)
        return (sin(a) * X_DP).roundToInt() to (sin(2 * a) * Y_DP).roundToInt()
    }
}

/** The controls tray: it slips away [HIDE_AFTER_MS] after the last touch, never while something is held. */
internal object DeskTray {
    const val HIDE_AFTER_MS = 6_000L

    /**
     * How long until the tray hides, given the last touch at [lastTouchMs]: null while
     * [holding] (dragging the volume, holding Lock PC), else never less than 0.
     */
    fun remaining(nowMs: Long, lastTouchMs: Long, holding: Boolean): Long? =
        if (holding) null else max(0L, lastTouchMs + HIDE_AFTER_MS - nowMs)
}

/** Night: the screen as dim as Android lets an app make it, chosen by hand or by the light sensor. */
internal object DeskNight {
    /** Window brightness at night, and while the tray is up at night. */
    const val BRIGHTNESS = 0.03f
    const val BRIGHTNESS_AWAKE = 0.15f

    /** Darker than this and the room is dark; it has to get brighter than [LEAVE_LUX] to count as lit again. */
    const val ENTER_LUX = 5f
    const val LEAVE_LUX = 15f

    /** A change has to hold this long before Desk clock follows it, so a passing hand or a car's lights don't. */
    const val SETTLE_MS = 4_000L

    /** Whether the room is dark now, given whether it was and the light sensor's [lux]. */
    fun dark(wasDark: Boolean, lux: Float): Boolean = if (wasDark) lux <= LEAVE_LUX else lux < ENTER_LUX
}

/**
 * How big the time is: as wide as the screen allows, after the safe insets and
 * the drift's room either side, for the font's width (Space Mono is widest).
 */
internal object DeskClockSize {
    /** The time's width per font size, by font, for "00:00"; AM/PM or seconds add [EXTRA]. */
    private val WIDE = mapOf(DeskStyle.Face.Sans to 2.45f, DeskStyle.Face.Serif to 2.1f, DeskStyle.Face.Mono to 2.85f)
    private const val EXTRA = 0.55f

    /** Stacked digits: "00" per font size, and the two rows' height. */
    private val TALL = mapOf(DeskStyle.Face.Sans to 1.25f, DeskStyle.Face.Serif to 1.05f, DeskStyle.Face.Mono to 1.42f)
    private const val STACKED_ROWS = 1.7f

    /**
     * The font size in dp for a screen of [widthDp] by [heightDp] with [insetX] and
     * [insetY] taken off in all, the clock in [face], with AM/PM ([h12]) or [seconds].
     * In landscape with [media] the clock has the left 58%.
     */
    fun dp(
        widthDp: Float,
        heightDp: Float,
        insetX: Float,
        insetY: Float,
        face: DeskStyle.Face,
        h12: Boolean,
        seconds: Boolean,
        landscape: Boolean,
        media: Boolean,
        stacked: Boolean,
    ): Float {
        val w = max(0f, widthDp - insetX - 2 * DeskDrift.X_DP)
        val h = max(0f, heightDp - insetY)
        if (!landscape && stacked) return min(w / TALL.getValue(face), h * 0.55f / STACKED_ROWS)
        val ems = WIDE.getValue(face) + (if (h12) EXTRA else 0f) + (if (seconds) EXTRA else 0f)
        if (!landscape) return min(w / ems, heightDp * 0.17f)
        return min((if (media) w * 0.58f else w) / ems, h * 0.42f)
    }
}
