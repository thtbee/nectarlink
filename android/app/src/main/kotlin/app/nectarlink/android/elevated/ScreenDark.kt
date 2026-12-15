// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.elevated

/**
 * How the helper turns the phone's own screen dark while the PC shows it
 * (InputServer's setDisplayPower), and in what order it tries.
 *
 * A mirror of the phone's screen needs that screen's display to keep drawing:
 * turning the whole display off froze the mirror on its last picture (#683),
 * so whatever darkens the screen for a mirror leaves the display on.
 *
 * 1. [Way.PANEL]: the panel's own power mode. The display keeps running.
 * 2. [Way.DISPLAY]: `requestDisplayPower`, Android 15 and newer, which turns
 *    the whole display off. Only while nothing shows the phone's screen: app
 *    windows on displays of their own keep running.
 * 3. [Way.BACKLIGHT]: the backlight node at 0, for a helper that may write
 *    it. The display stays on, so a mirror keeps moving behind a black panel
 *    (#1314: ColorOS, where the panel path can't be used). Elevated runs the
 *    helper as the shell user, through root too (#1250), and most phones
 *    keep the node for the system alone, so this is rare.
 * 4. [Way.DIM]: the screen brightness setting at 0, which some phones ignore
 *    (ColorOS 16) and Android 16 can leave dim but lit (#217).
 *
 * When the screen comes back on, its brightness is pushed to the panel again
 * ([nudge]), whichever way it went dark: Android never saw a panel turned off
 * on its own, so it doesn't send the brightness again, and some panels come
 * back with their backlight still at 0 (#1314, ColorOS 16).
 */
internal object ScreenDark {
    enum class Way {
        /** SurfaceControl's power mode for the built-in panels. */
        PANEL,

        /** `IDisplayManager.requestDisplayPower`: the built-in display off. */
        DISPLAY,

        /** The panel's backlight node at 0, where the helper may write it. */
        BACKLIGHT,

        /** The screen brightness setting at 0. */
        DIM,
    }

    /** Android 15, where `requestDisplayPower` came in. */
    private const val ANDROID_15 = 35

    /**
     * Whether something shows the phone's own screen, so its display must keep
     * drawing. With nothing open on the helper, the screen is being mirrored or
     * is about to be: the app turns the screen off just before it opens the
     * helper's mirror, and a screen capture runs in the app, out of the
     * helper's sight. Only app windows alone, none of them a mirror of the
     * screen ([screenMirrors]), leave the screen unseen.
     */
    fun screenShown(windows: Int, screenMirrors: Int): Boolean = windows == 0 || screenMirrors > 0

    /**
     * The ways to try, in order, to turn the phone's screen dark on Android
     * [sdk], for a helper that may write the [backlight] node or not, while the
     * screen is [shown] or not.
     */
    fun offWays(sdk: Int, backlight: Boolean, shown: Boolean): List<Way> = buildList {
        add(Way.PANEL)
        if (!shown && sdk >= ANDROID_15) add(Way.DISPLAY)
        if (backlight) add(Way.BACKLIGHT)
        add(Way.DIM)
    }

    /**
     * Whether the screen asked dark again stays dark the way it already is
     * ([way]): not a whole display off once the screen is [shown], which would
     * freeze its mirror, and not a dimmed screen, which is only the last resort
     * and is tried again from the top.
     */
    fun keeps(way: Way, shown: Boolean): Boolean = when (way) {
        Way.DISPLAY -> !shown
        Way.DIM -> false
        Way.PANEL, Way.BACKLIGHT -> true
    }

    /**
     * What a helper keeps while the screen is dark, for the next one if it was
     * killed: an earlier helper's panel turned off stayed off, and a screen
     * dimmed to 0 kept a brightness of 0 even after a restart.
     */
    const val RECORD = "/data/local/tmp/.nectarlink-dark"

    /** The [RECORD] of a screen dark through [way] in boot [bootId], with the brightness a dim one gets back. */
    fun record(bootId: String, way: Way, brightness: Int?): String = "$bootId ${way.name} ${brightness ?: -1}\n"

    /** What an earlier helper left dark: how, the brightness to put back, and whether it was in this boot. */
    data class Leftover(val way: Way, val brightness: Int?, val sameBoot: Boolean)

    /**
     * What a new helper does with a [left]over dark, on a phone [awake] or
     * not (null: it can't say), whose brightness setting reads [brightness]
     * now: [light] the screen the usual way, put back [brightness] (only one
     * still at 0: one changed since is the user's), and count the backlight
     * as [litBefore] it went dark, so a panel still black afterwards is
     * cycled as #1314's are (only on a phone known awake).
     */
    data class Restore(val light: Boolean, val brightness: Int?, val litBefore: Boolean)

    fun restore(left: Leftover, awake: Boolean?, brightness: Int?): Restore {
        val putBack = left.brightness?.takeIf { brightness == 0 }
        val light = left.sameBoot && awake != false
        val litBefore = light && awake == true && (left.way == Way.BACKLIGHT || left.way == Way.PANEL)
        return Restore(light, putBack, litBefore)
    }

    /**
     * Whether a screen kept dark for the PC was let go ([PanelPower.Step.LET_GO])
     * because the phone went to sleep ([interactive] false; null can't say),
     * while the PC asked for it dark ([asked]): the PC then stops asking this
     * mirroring, and nothing darkens it again when it wakes (#1424).
     */
    fun sleptForPc(step: PanelPower.Step, interactive: Boolean?, asked: Boolean): Boolean =
        step == PanelPower.Step.LET_GO && interactive == false && asked

    /** The leftover a [RECORD]'s [text] keeps, read in boot [bootId]; null when there's none or it can't be read. */
    fun parseRecord(text: String?, bootId: String?): Leftover? {
        val parts = text?.trim()?.split(' ')?.takeIf { it.size == 3 } ?: return null
        val way = Way.entries.firstOrNull { it.name == parts[1] } ?: return null
        val brightness = parts[2].toIntOrNull() ?: return null
        val sameBoot = !bootId.isNullOrBlank() && parts[0] == bootId
        return Leftover(way, brightness.takeIf { it >= 0 }, sameBoot)
    }

    /**
     * Whether a screen gone dark through [way] on Android [sdk] is watched and
     * darkened again: a panel on Android 16, which turns it back on by itself
     * ([PanelPower]), and the backlight on every release, which the phone's own
     * brightness (adaptive brightness, say) writes over.
     */
    fun watched(way: Way?, sdk: Int): Boolean = when (way) {
        Way.BACKLIGHT -> true
        Way.PANEL -> PanelPower.keepsOff(sdk)
        Way.DISPLAY, Way.DIM, null -> false
    }

    /**
     * What a check on a screen kept dark through [way] does ([PanelPower.check]
     * has the rest). A backlight is darkened again at every check, as reading
     * its node costs next to nothing and the phone may light it at any time,
     * and stays dark on a phone that can't say whether it's awake.
     */
    fun watch(way: Way, interactive: Boolean?, wasAwake: Boolean, now: Long, lastOff: Long): PanelPower.Step {
        val backlight = way == Way.BACKLIGHT
        val step = PanelPower.check(if (backlight) interactive ?: true else interactive, wasAwake, now, lastOff)
        return if (backlight && step == PanelPower.Step.WAIT) PanelPower.Step.TURN_OFF else step
    }

    /**
     * How long a brightness pushed as a [nudge] is held before it's let go:
     * a few frames, so the display controller sends it to the panel before
     * the brightness it had comes back.
     */
    const val NUDGE_MS = 150L

    /** How far from the brightness the screen had a [nudge] goes, on Android's 0 to 1 scale. */
    private const val NUDGE_STEP = 0.1f

    /**
     * A brightness, on Android's 0 to 1 scale, a step away from [current] (the
     * screen's brightness, null when it couldn't be read), held for a moment
     * before the screen's own brightness is let back. Android sends a
     * brightness to the panel only when it changes, so the same value again
     * would never reach a backlight left at 0 (#1314). It goes down from a
     * bright screen and up from a dim one, so it stays inside the scale.
     */
    fun nudge(current: Float?): Float {
        val now = current?.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: return 0.5f
        return if (now >= 0.5f) now - NUDGE_STEP else now + NUDGE_STEP
    }

    /**
     * How a release's `IDisplayManager.setTemporaryBrightness` is called, the
     * slider's own while it's dragged: it lights the panel without saving a
     * brightness or teaching adaptive brightness anything, and doesn't touch
     * the display's power, so a mirror keeps moving.
     */
    enum class Temporary {
        /** `(int displayId, float brightness)`, Android 12 and newer. */
        DISPLAY_FLOAT,

        /** `(float brightness)`, Android 11. */
        FLOAT,

        /** `(int brightness)`, 0 to 255, Android 10 and older. */
        INT,
    }

    /** Which [Temporary] a method taking [params] is; null when it's none of them. */
    fun temporary(params: List<Class<*>>): Temporary? {
        val int = Int::class.javaPrimitiveType
        val float = Float::class.javaPrimitiveType
        return when (params) {
            listOf(int, float) -> Temporary.DISPLAY_FLOAT
            listOf(float) -> Temporary.FLOAT
            listOf(int) -> Temporary.INT
            else -> null
        }
    }

    /**
     * The arguments that set the temporary brightness to [brightness] (0 to 1)
     * on [display] through [form], or let it go when [brightness] is null: NaN
     * for the float forms, -1 for the old int one.
     */
    fun temporaryArgs(form: Temporary, display: Int, brightness: Float?): Array<Any> = when (form) {
        Temporary.DISPLAY_FLOAT -> arrayOf(display, brightness ?: Float.NaN)
        Temporary.FLOAT -> arrayOf(brightness ?: Float.NaN)
        Temporary.INT -> arrayOf(brightness?.let { Math.round(it.coerceIn(0f, 1f) * 255f) } ?: -1)
    }

    /** The ways tried, in turn, to light the panel again after the screen was dark (#1314). */
    enum class Relight {
        /** A [nudge] held for a moment and let go: the brightness slider's own way. */
        NUDGE,

        /**
         * The built-in display's power turned off and on (Android 15 and newer), so
         * Android sends its brightness to the panel afresh. ColorOS 16 needs it where
         * a [NUDGE] left the backlight at 0.
         */
        POWER_CYCLE,
    }

    /** How long the panel is given to light up before its backlight is read back. */
    const val RELIGHT_SETTLE_MS = 250L

    /** How long the display's power stays off in a [Relight.POWER_CYCLE]. */
    const val POWER_CYCLE_MS = 80L

    /** Whether backlight nodes reading [values] are lit: null when none could be read. */
    fun lit(values: List<Int>): Boolean? = if (values.isEmpty()) null else values.any { it > 0 }

    /**
     * What to try after [done], given whether the backlight read lit before the
     * screen went dark ([litBefore]) and whether it does now ([litNow]). Only a
     * backlight seen lit before and reading 0 now counts as dark: a node the
     * panel doesn't use reads 0 all along. Null when there's nothing more to
     * do: lit, unknown, or every way tried.
     */
    fun nextRelight(done: Relight, litBefore: Boolean?, litNow: Boolean?): Relight? = when {
        litBefore != true || litNow != false -> null
        done == Relight.NUDGE -> Relight.POWER_CYCLE
        else -> null
    }

    /** What the helper's log says a way is. */
    fun label(way: Way): String = when (way) {
        Way.PANEL -> "setDisplayPowerMode"
        Way.DISPLAY -> "requestDisplayPower"
        Way.BACKLIGHT -> "the backlight"
        Way.DIM -> "brightness 0"
    }
}
