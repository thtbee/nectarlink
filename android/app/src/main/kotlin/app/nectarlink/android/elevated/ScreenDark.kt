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
 * back with their backlight still at 0 (#1314, ColorOS 16). A phone with a
 * scale of its own (ColorOS 16: 2 to 4095) is nudged and restored on that
 * scale through the public setting ([restoreSteps]), since NaN is that
 * phone's floor; Android's 0 to 1 release keeps its NaN and is only read back
 * as a fallback ([fellToFloor]).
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

    /** Above this, a brightness scale is the phone's own, not Android's 0 to 1. */
    private const val UNIT_SCALE = 1.5f

    /** How much of a phone scale's range a release must fall below its target to be the floor. */
    private const val FLOOR_SHARE = 0.1f

    /** How far below the brightness before a push a readback must fall to count as dark. */
    private const val LOW_SHARE = 0.8f

    /** How long a release is given to reach the panel before it's read back. */
    const val RELEASE_SETTLE_MS = 150L

    /**
     * The brightness read from one `BrightnessInfo`: the setting ([value]), what
     * the panel shows ([adjusted], null when it can't be read), and the scale
     * it is on ([minimum] to [maximum]). ColorOS 16 reads 1998, 1572, 2 and
     * 4095; AOSP reads 0 to 1.
     */
    data class Reading(val value: Float, val adjusted: Float?, val minimum: Float, val maximum: Float) {
        /** Whether this phone uses a scale of its own, not Android's 0 to 1. */
        val deviceScale: Boolean get() = maximum > UNIT_SCALE
    }

    /**
     * What the screen showed just before it went dark: [reading] and whether
     * the backlight was [lit] at that moment, with the highest backlight
     * [node]. The reading is null when it couldn't be read, and then nothing
     * is guessed.
     */
    data class BeforeOff(val reading: Reading?, val lit: Boolean?, val node: Int?)

    /** A [Reading], or null unless its value and range are finite and ordered. */
    fun reading(value: Float?, adjusted: Float?, minimum: Float?, maximum: Float?): Reading? {
        if (value == null || minimum == null || maximum == null) return null
        if (!value.isFinite() || !minimum.isFinite() || !maximum.isFinite()) return null
        if (maximum < minimum) return null
        return Reading(value, adjusted?.takeIf { it.isFinite() }, minimum, maximum)
    }

    /**
     * A brightness a step away from [current] (the screen's setting, null when
     * it couldn't be read), on the [minimum] to [maximum] scale the phone
     * reads. On Android's 0 to 1 scale that is [nudge]'s 0.1; on a phone's own
     * (ColorOS 16: 2 to 4095) it is 1% of the range, at least one unit, so a
     * setting of 1998 is nudged to 2039 instead of being clamped to 0.9.
     * Android sends a brightness to the panel only when it changes, so the
     * same value again would never reach a backlight left at 0 (#1314). On
     * Android's 0 to 1 scale the nudge is held for a moment and let back
     * (NaN); on a phone's own scale it is a public setting write, then the
     * screen's brightness is written back ([restoreSteps]). It goes down from
     * a bright screen and up from a dim one, so it stays inside the scale.
     */
    fun nudge(current: Float?, minimum: Float, maximum: Float): Float {
        if (!minimum.isFinite() || !maximum.isFinite() || maximum <= UNIT_SCALE || maximum < minimum) {
            return nudge(current)
        }
        val middle = minimum + (maximum - minimum) / 2f
        val now = current?.takeIf { it.isFinite() }?.coerceIn(minimum, maximum) ?: return middle
        val step = maxOf(1f, (maximum - minimum) * 0.01f)
        return if (now >= middle) (now - step).coerceIn(minimum, maximum) else (now + step).coerceIn(minimum, maximum)
    }

    /** [nudge] on Android's own 0 to 1 scale, unchanged for phones that use it. */
    fun nudge(current: Float?): Float {
        val now = current?.takeIf { it.isFinite() }?.coerceIn(0f, 1f) ?: return 0.5f
        return if (now >= 0.5f) now - NUDGE_STEP else now + NUDGE_STEP
    }

    /**
     * What `setBrightness` is given to write [reading]'s brightness back. Its
     * input is on the same scale as `BrightnessInfo.brightness` (measured:
     * ColorOS 16 takes 0 to 4095, AOSP 0 to 1), so it is the reading itself.
     */
    fun settingValue(reading: Reading): Float = reading.value

    /** One call a relight makes: a temporary brightness, its release, or the setting written back. */
    sealed interface Step {
        /** `setTemporaryBrightness` to [brightness]. */
        data class Temporary(val brightness: Float) : Step

        /** Let the temporary brightness go ([releaseArgs]). */
        data object Release : Step

        /** `setBrightness` to [brightness], the public path that also clears a temporary one. */
        data class Setting(val brightness: Float) : Step
    }

    /**
     * What a relight sends, in order. On Android's 0 to 1 scale: a temporary
     * [nudge], then its NaN release, exactly the old push. On a phone's own
     * scale: the same nudge through the public `setBrightness`, then the
     * brightness itself written back ([settingValue]). No temporary brightness
     * and no release at all there: `setBrightness` both clears
     * `mTemporaryScreenBrightness` and relights the panel, while every
     * release sentinel is that phone's floor (ColorOS 16: adjusted 2.0, node 28).
     */
    fun restoreSteps(reading: Reading): List<Step> {
        val nudge = nudge(reading.value, reading.minimum, reading.maximum)
        return if (reading.deviceScale) {
            listOf(Step.Setting(nudge), Step.Setting(settingValue(reading)))
        } else {
            listOf(Step.Temporary(nudge), Step.Release)
        }
    }

    /**
     * Whether letting a temporary brightness go fell to the phone's floor
     * instead of giving the screen's brightness back: [before] was read just
     * before the screen went dark, and either [adjusted] now is more than
     * [FLOOR_SHARE] of the range below the one read then (ColorOS 16: 2.0
     * where it was 1572), or the backlight [node] now is under half what it
     * was. Phone-scale phones never release (their NaN is the floor), so this
     * is Android's 0 to 1 fallback; there a normal release reads back where it
     * was and this stays false. False when there is nothing to compare.
     */
    fun fellToFloor(before: BeforeOff?, adjusted: Float?, node: Int?): Boolean {
        val read = before?.reading ?: return false
        val range = read.maximum - read.minimum
        val target = read.adjusted
        if (target != null && adjusted != null && adjusted.isFinite() && range > 0f &&
            adjusted < target - range * FLOOR_SHARE
        ) {
            return true
        }
        val was = before.node
        return was != null && was > 0 && node != null && node * 2 < was
    }

    /**
     * Whether a brightness read back after a push is clearly below [before],
     * the one read before it (ColorOS 16: adjusted 2.0 where it was 1572), at
     * under [LOW_SHARE] of it. False when either can't be read: nothing is
     * guessed about the screen's state.
     */
    fun fellBelow(before: Float?, after: Float?): Boolean {
        if (before == null || after == null) return false
        if (!before.isFinite() || !after.isFinite()) return false
        return after < before * LOW_SHARE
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
     * The arguments that set the temporary brightness to [brightness] on
     * [display] through [form], or let it go ([releaseArgs]) when [brightness]
     * is null.
     */
    fun temporaryArgs(form: Temporary, display: Int, brightness: Float?): Array<Any> =
        if (brightness == null) {
            releaseArgs(form, display)
        } else {
            when (form) {
                Temporary.DISPLAY_FLOAT -> arrayOf(display, brightness)
                Temporary.FLOAT -> arrayOf(brightness)
                Temporary.INT -> arrayOf(Math.round(brightness.coerceIn(0f, 1f) * 255f))
            }
        }

    /**
     * The brightness that lets a temporary brightness go: NaN, the AOSP
     * convention. One place, so a phone with another convention (ColorOS 16 may
     * take -1, the old int one) is changed here alone.
     */
    fun releaseBrightness(): Float = Float.NaN

    /** The arguments that let the temporary brightness go through [form]. */
    fun releaseArgs(form: Temporary, display: Int): Array<Any> = when (form) {
        Temporary.DISPLAY_FLOAT -> arrayOf(display, releaseBrightness())
        Temporary.FLOAT -> arrayOf(releaseBrightness())
        Temporary.INT -> arrayOf(-1)
    }

    /** The ways tried, in turn, to light the panel again after the screen was dark (#1314). */
    enum class Relight {
        /** A [nudge], then the setting written back on a phone's own scale or NaN released on Android's. */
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
     * panel doesn't use reads 0 all along. [low] is a brightness read back
     * below the one before the push: that is dark too, even where the node
     * reads lit (ColorOS 16's floor is 28, not 0), so it has the display's
     * power cycled just the same. Null when there's nothing more to do: lit,
     * unknown, or every way tried.
     */
    fun nextRelight(done: Relight, litBefore: Boolean?, litNow: Boolean?, low: Boolean = false): Relight? = when {
        done != Relight.NUDGE -> null
        low -> Relight.POWER_CYCLE
        litBefore != true || litNow != false -> null
        else -> Relight.POWER_CYCLE
    }

    /** What the helper's log says a way is. */
    fun label(way: Way): String = when (way) {
        Way.PANEL -> "setDisplayPowerMode"
        Way.DISPLAY -> "requestDisplayPower"
        Way.BACKLIGHT -> "the backlight"
        Way.DIM -> "brightness 0"
    }
}
