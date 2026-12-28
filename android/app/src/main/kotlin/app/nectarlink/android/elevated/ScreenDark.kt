// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import kotlin.math.roundToInt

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
 * When the screen comes back on, its brightness is pushed to the panel again,
 * whichever way it went dark. Android 13 and newer phones whose BrightnessInfo
 * range is wider than 0..1 use the panel's own scale ([RawRelight]); every
 * other phone, and Android 12 and older, keeps the 0..1 [nudge] path.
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
    const val RECORD = "/data/local/tmp/.nectarlink-trial-dark"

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

    /** How long the step brightness B1 is held before setBrightness writes the target B2. */
    const val STEP_HOLD_MS = 120L

    /** How long the display's power stays off in a power cycle. */
    const val POWER_CYCLE_MS = 80L

    /** How long verification keeps reading the backlight after the push or the power cycle. */
    const val LIT_WAIT_MS = 500L

    /** How long to sleep between reads while [LIT_WAIT_MS] lasts. */
    const val LIT_POLL_MS = 100L

    /** Android 13, where setBrightness and BrightnessInfo's range came in. */
    private const val ANDROID_13 = 33

    /** The widest upper bound of Android's 0..1 brightness scale; above it is a panel's own scale. */
    private const val RAW_SCALE_MAX = 1.5f

    /**
     * Whether [sdk] and the [maximum] read from BrightnessInfo use [RawRelight].
     * The panel's own scale starts above Android's 0..1 range (with room for
     * high-brightness and thermal reports); Android 12 and older, a 0..1 range,
     * and an unreadable range all keep the legacy [nudge] path.
     */
    fun usesRawScale(sdk: Int, maximum: Float?): Boolean =
        sdk >= ANDROID_13 && maximum != null && maximum.isFinite() && maximum > RAW_SCALE_MAX

    /**
     * A brightness read from BrightnessInfo: the brightness the display reports now
     * and the range it is on. ColorOS reports these on its own scale (2..4095),
     * not Android's 0..1, and IDisplayManager.setBrightness takes the same raw
     * scale.
     */
    data class Reading(val brightness: Float, val minimum: Float, val maximum: Float?)

    /**
     * Whether backlight nodes reading [values] are lit: null when none could be read.
     * Any non-zero value counts as lit, including the floor of 28 seen after the old
     * NaN release. That floor came from an old release path, not from [RawRelight]:
     * [RawRelight] never sends NaN (0..1 displays on Android 13 and newer still use
     * the legacy [nudge] path). Do not replace this with a threshold probe;
     * brightness 28 is still a lit backlight.
     */
    fun lit(values: List<Int>): Boolean? = if (values.isEmpty()) null else values.any { it > 0 }

    /**
     * What the legacy 0..1 path tries after [done], given whether the backlight
     * read lit before the screen went dark ([litBefore]) and whether it does
     * now ([litNow]). Only a backlight seen lit before and reading 0 now counts
     * as dark: a node the panel doesn't use reads 0 all along. Null when
     * there's nothing more to do: lit, unknown, or every way tried.
     */
    fun nextRelight(done: Relight, litBefore: Boolean?, litNow: Boolean?): Relight? = when {
        litBefore != true || litNow != false -> null
        done == Relight.NUDGE -> Relight.POWER_CYCLE
        else -> null
    }

    /**
     * One look at the backlight nodes: whether they read lit ([lit]) and every node
     * path with the value it read, for the log only. [NodeReading.detail] is only
     * logged, next to the outcome of a check; it never takes part in a decision.
     */
    data class NodeReading(val lit: Boolean?, val detail: String?)

    /**
     * The brightness B1 sets: [brightness] clamped into [minimum]..[maximum],
     * then about 1% of that value lower (rounded to the nearest whole step, at
     * least 1), so Android sees a different brightness and sends it to the
     * panel. Stepping down first is the direction that does not push an
     * auto-brightness curve up; only a brightness at the bottom of the range
     * steps up instead. The result always stays inside [minimum]..[maximum]:
     * when the 1% step does not fit (a narrow range), one whole step down or up
     * is used instead.
     *
     * A brightness at 0 on a 0..1 scale and one above the reported maximum
     * (HBM or a thermal cap) are clamped into the range first rather than
     * rejected. Null when a value is not finite, the range is invalid
     * (negative minimum, maximum below minimum, or no finite maximum), or the
     * range holds no other value to step to (a flat range, or a brightness so
     * large that one step cannot move it).
     */
    fun stepAway(brightness: Float, minimum: Float, maximum: Float?): Float? {
        if (!brightness.isFinite() || !minimum.isFinite() || maximum == null || !maximum.isFinite()) return null
        if (minimum < 0f || maximum < minimum) return null
        val clamped = brightness.coerceIn(minimum, maximum)
        val step = maxOf(1f, (clamped / 100f).roundToInt().toFloat())
        val candidate = when {
            clamped - step >= minimum -> clamped - step
            clamped + step <= maximum -> clamped + step
            clamped - 1f >= minimum -> clamped - 1f
            clamped + 1f <= maximum -> clamped + 1f
            else -> return null
        }
        return candidate.takeIf { it != brightness && it >= minimum && it <= maximum }
    }

    /**
     * Whether a relight may turn the whole display off and on again. All three
     * proofs are needed: Android 15 or newer, where requestDisplayPower can
     * bring the whole display back; the screen went dark through its panel
     * ([wasWay] is [Way.PANEL]); and the backlight node was seen lit before it
     * went dark ([backlightLitBefore] is true). Without them a dark node may
     * belong to a screen this helper can't read, and turning its display off
     * could leave the phone dark.
     */
    fun powerCycleAllowed(sdk: Int, wasWay: Way?, backlightLitBefore: Boolean?): Boolean =
        sdk >= ANDROID_15 && wasWay == Way.PANEL && backlightLitBefore == true

    /**
     * Asks the display back on, with one second try after a failed first ask.
     * The caller hands the still-off display to the next attempt and keeps the
     * persistent recovery record when this returns false. An exception from
     * [sleep] (including [InterruptedException]) is logged and does not skip
     * the retry; an interrupt is restored afterwards.
     */
    fun bringBack(on: () -> Boolean, sleep: (Long) -> Unit, log: (String) -> Unit): Boolean {
        if (on()) return true
        log("relight: the display didn't come back; retrying")
        var interrupted = false
        try {
            sleep(POWER_CYCLE_MS)
        } catch (t: Throwable) {
            if (t is InterruptedException) interrupted = true
            log("relight: retry wait: $t")
        }
        return try {
            on()
        } finally {
            if (interrupted) Thread.currentThread().interrupt()
        }
    }

    /**
     * The relight chain run once the phone's screen was asked back on:
     *
     * 1. Settle [RELIGHT_SETTLE_MS], then read the backlight: lit means there
     *    is nothing to do. An unreadable node does not stop the push; only a
     *    later readable dark result can lead to the power cycle.
     * 2. Android 13 and newer, still not known lit, on a release with
     *    setBrightness: B1, setBrightness at [stepAway]'s value about 1% away
     *    from S inside its BrightnessInfo range, held [STEP_HOLD_MS]; then
     *    B2, setBrightness at S itself. S, its minimum and its maximum are
     *    read from BrightnessInfo at this moment; getBrightness is never
     *    used, because on this ColorOS in automatic mode it reports a third
     *    value that moves the user's slider when written back. Without
     *    setBrightness the push is skipped. Verify.
     * 3. Android 15 and newer, still dark, and [powerCycleAllowed]: the
     *    display's power off, [POWER_CYCLE_MS], and on again. Verify.
     * 4. Still dark: log it and stop; touching the brightness slider is the
     *    user's way out.
     *
     * This raw-scale chain is used only when [usesRawScale] is true. Android
     * 12 and older and phones reporting a 0..1 range keep the legacy [nudge]
     * path instead.
     *
     * The push only calls setBrightness, twice, and never the temporary
     * brightness (setTemporaryBrightness): on ColorOS that call is often
     * refused by the system (logcat: `reset temporaryScreenBrightness to
     * invalid.`), so the earlier A-then-B chain had nothing to release. A
     * second setBrightness at the value already showing is dropped as a
     * repeat write (logcat: `disallow repeat write for screen_brightness`),
     * so it never reached the panel either. Stepping to a different value
     * and back gives DisplayManager a real change both times; on the OPPO
     * PLG110 (ColorOS 17, Android 17) the backlight was lit again within
     * about 20 ms on every try (4 of 4), with no temporary brightness and no
     * power cycle. B1 and its direction use only BrightnessInfo's minimum and
     * maximum as bounds. The dip shows as a brief ~1% move of the brightness
     * slider for the hold, which is accepted.
     *
     * The checks after the push and after the power cycle each wait up to
     * [LIT_WAIT_MS] for the backlight to read lit (reading again every
     * [LIT_POLL_MS]); the first check after the settle is a single read.
     *
     * No step sends NaN (on this ColorOS, a NaN temporary brightness clamps
     * the panel to a floor of 2.0), neither write is retried, and a step that
     * fails or throws only moves the chain on to the next one. If B1 was
     * accepted but the [STEP_HOLD_MS] hold throws or B2 fails, the panel is
     * left one step away from the target until the next brightness write.
     * That is accepted on purpose: no cleanup push and no retry keep the
     * chain simple, the residual is reversible and the window is short. The
     * display calls are passed in so the order and the fall-through can be
     * tested on the JVM; InputServer supplies the real ones.
     */
    class RawRelight(
        private val sdk: Int,
        private val backlightLitBefore: Boolean?,
        private val wasWay: Way?,
        private val probe: () -> NodeReading?,
        private val reread: () -> Reading?,
        private val hasSetBrightness: Boolean,
        private val setBrightness: (Float) -> Boolean,
        private val power: (Boolean) -> Boolean,
        private val sleep: (Long) -> Unit,
        private val log: (String) -> Unit,
        private val clock: () -> Long = { System.nanoTime() },
    ) {
        private enum class Seen { LIT, DARK, UNKNOWN, FAILED }

        /** The node values from the last [read], for the log only; null when the read gave none. */
        private var nodes: String? = null

        /** How long the last [awaitLit] waited before returning, in milliseconds, for the lit log line only. */
        private var waited = 0L

        /** The node values from the last check, or "unreadable": appended to the check's report line only. */
        private fun nodeValues(): String = ", nodes: " + (nodes ?: "unreadable")

        /** Runs the chain; true when the backlight is seen lit at the end. */
        fun run(): Boolean {
            try {
                sleep(RELIGHT_SETTLE_MS)
            } catch (t: Throwable) {
                log("relight: settle: $t")
            }
            val seen = read()
            val readable = seen != null
            when (seen) {
                true -> {
                    log("relight: already lit" + nodeValues())
                    return true
                }
                null -> log("relight: the backlight can't be read: still pushing" + nodeValues())
                false -> {}
            }
            if (sdk < ANDROID_13) {
                log("relight: Android $sdk has no relight push" + nodeValues())
                return false
            }
            return when (push()) {
                Seen.LIT -> true
                Seen.UNKNOWN -> false
                Seen.DARK -> cycle()
                Seen.FAILED -> if (readable) {
                    cycle()
                } else {
                    log("relight: giving up: the backlight can't be read, so no power cycle" + nodeValues())
                    false
                }
            }
        }

        /**
         * The node read: null when it can't be read or the read itself throws.
         * The node values from this one probe are kept for [nodeValues]; the
         * decision is still [NodeReading.lit] alone.
         */
        private fun read(): Boolean? {
            nodes = null
            val reading = try {
                probe()
            } catch (t: Throwable) {
                log("relight: backlight read: $t")
                null
            }
            nodes = reading?.detail
            return reading?.lit
        }

        /**
         * The check after the push has landed: reads the backlight again until
         * it is lit, [LIT_WAIT_MS] has passed since [clock] said the wait
         * began, or the node can't be read. Waiting is verification timing
         * only: true is lit, false still dark after the whole wait, null
         * unreadable at once (no polling). [waited] is the time this took.
         */
        private fun awaitLit(): Boolean? {
            val start = clock()
            while (true) {
                val seen = read() ?: return null
                waited = (clock() - start) / 1_000_000L
                if (seen) return true
                if (waited >= LIT_WAIT_MS) return false
                try {
                    sleep(LIT_POLL_MS)
                } catch (t: Throwable) {
                    log("relight: waiting for the backlight: $t")
                    return false
                }
            }
        }

        /**
         * B1, then B2: setBrightness at a step away from the target, hold
         * [STEP_HOLD_MS], then setBrightness at the target itself. Anything
         * that keeps the push from finishing falls through with [Seen.FAILED];
         * neither write is retried.
         */
        private fun push(): Seen {
            if (!hasSetBrightness) {
                log("relight: no setBrightness on this release: skipping the push")
                return Seen.FAILED
            }
            val reading = try {
                reread()
            } catch (t: Throwable) {
                log("relight: reading the brightness: $t")
                null
            }
            if (reading == null) {
                log("relight: no brightness reading now: skipping the push")
                return Seen.FAILED
            }
            val target = reading.brightness
            val min = reading.minimum
            val max = reading.maximum
            val step = ScreenDark.stepAway(target, min, max)
            if (step == null) {
                log("relight: brightness $target in $min..$max can't be stepped: skipping the push")
                return Seen.FAILED
            }
            val b1 = try {
                setBrightness(step)
            } catch (t: Throwable) {
                log("relight: setBrightness($step): $t")
                null
            }
            if (b1 != true) {
                if (b1 == false) log("relight: setBrightness($step) didn't take")
                return Seen.FAILED
            }
            try {
                sleep(STEP_HOLD_MS)
            } catch (t: Throwable) {
                log("relight: holding setBrightness($step): $t")
                return Seen.FAILED
            }
            val b2 = try {
                setBrightness(target)
            } catch (t: Throwable) {
                log("relight: setBrightness($target): $t")
                null
            }
            if (b2 != true) {
                if (b2 == false) log("relight: setBrightness($target) didn't take")
                return Seen.FAILED
            }
            val after = "setBrightness($step) then setBrightness($target)"
            return when (awaitLit()) {
                true -> {
                    log("relight: lit after $after, waited $waited ms" + nodeValues())
                    Seen.LIT
                }
                false -> {
                    log("relight: still dark after $after" + nodeValues())
                    Seen.DARK
                }
                null -> {
                    log("relight: the backlight can't be read after $after: no more pushes" + nodeValues())
                    Seen.UNKNOWN
                }
            }
        }

        /**
         * The last step: the display's power off, [POWER_CYCLE_MS], and on
         * again when [powerCycleAllowed] says the proofs are there. A clean
         * false from power-off means the display was never turned off, so
         * power-on is skipped; if power-off succeeded or threw, power-on
         * always runs in the finally block. A failed or throwing power-on
         * returns at once without polling. Still dark afterwards is logged and
         * given up on.
         */
        private fun cycle(): Boolean {
            if (!ScreenDark.powerCycleAllowed(sdk, wasWay, backlightLitBefore)) {
                log("relight: giving up: no power cycle for sdk $sdk, went dark through $wasWay, backlight lit before $backlightLitBefore" + nodeValues())
                return false
            }
            log("relight: power cycle: off, " + ScreenDark.POWER_CYCLE_MS + " ms, on")
            var needsPowerOn = false
            var up: Boolean? = null
            try {
                val down = try {
                    power(false)
                } catch (t: Throwable) {
                    needsPowerOn = true
                    log("relight: power off: $t")
                    null
                }
                if (down == false) {
                    log("relight: power off didn't take: giving up" + nodeValues())
                    return false
                }
                needsPowerOn = true
                if (down == true) {
                    try {
                        sleep(ScreenDark.POWER_CYCLE_MS)
                    } catch (t: Throwable) {
                        log("relight: power cycle: $t")
                    }
                }
            } finally {
                if (needsPowerOn) {
                    up = try {
                        power(true)
                    } catch (t: Throwable) {
                        log("relight: power on: $t")
                        null
                    }
                }
            }
            if (up != true) {
                if (up == false) log("relight: power on didn't take: giving up" + nodeValues())
                return false
            }
            return when (awaitLit()) {
                true -> {
                    log("relight: lit after the power cycle, waited $waited ms" + nodeValues())
                    true
                }
                false -> {
                    log("relight: still dark after the power cycle: giving up" + nodeValues())
                    false
                }
                null -> {
                    log("relight: the backlight can't be read after the power cycle: giving up" + nodeValues())
                    false
                }
            }
        }
    }

    /** What the helper's log says a way is. */
    fun label(way: Way): String = when (way) {
        Way.PANEL -> "setDisplayPowerMode"
        Way.DISPLAY -> "requestDisplayPower"
        Way.BACKLIGHT -> "the backlight"
        Way.DIM -> "brightness 0"
    }
}
