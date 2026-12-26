// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.view.MotionEvent

/**
 * When an app window needs the phone woken so it takes touches (#483, #528).
 *
 * Android drops injected touches on a display whose power group is asleep
 * (typed keys still go through), so a locked phone left its windows view
 * only. A window on a plain display, or on a virtual device's display that
 * says it went to sleep, gets the phone woken with its own screen kept dark
 * (InputServer.wakeForWindow).
 *
 * On a stock phone a virtual device's display stays awake while the phone
 * sleeps (that's what its own power group is for), and the phone isn't woken
 * for it. Xiaomi's HyperOS (and MIUI before it) puts that display to sleep
 * along with the phone, wake lock or not, and doesn't say so when asked about
 * the display (#528, #801). There, a phone that's asleep counts as its
 * windows being asleep too. Every report of this comes from Xiaomi's ROM
 * (#528 POCO F5 Pro, #664 Xiaomi 15, a Redmi 12 Pro). Telling it from the
 * touches themselves isn't open to the helper: Android reports a touch it
 * dropped for the lock as delivered.
 *
 * Even there the phone is woken only when a window opens (its app can't
 * start otherwise, #1221) or a touch, scroll or gamepad goes to one, not
 * while one is only watched, and that input waits for the wake so it isn't
 * lost. While it's woken for windows its own screen counts as
 * used, so it doesn't time out and go back to sleep between taps.
 *
 * Awake isn't enough on its own: a screen dimmed for want of use took the
 * first touch only to light up again, so input counts as a touch first
 * ([undim]).
 */
internal object WindowWake {
    /**
     * Whether input sent to a window now would be dropped, its display asleep:
     * [displayInteractive] is what Android says about the display (null: it
     * can't say), [phoneInteractive] about the phone, and [sleepsWithPhone]
     * whether this phone's window displays sleep with it whatever they say.
     */
    fun asleep(displayInteractive: Boolean?, phoneInteractive: Boolean?, sleepsWithPhone: Boolean): Boolean =
        displayInteractive == false || (sleepsWithPhone && phoneInteractive == false)

    /**
     * Whether a window's twice-a-second check, with nothing sent to it, wakes
     * the phone. A display that says it's asleep always does. On a phone whose
     * windows sleep with it, only a phone already woken for windows
     * ([wokenForWindows]) that went to sleep again: its power button was
     * pressed, and then its screen lights up as usual. One that was never
     * woken for them waits for input, so a window only watched never wakes it.
     */
    fun wakeWhileIdle(
        displayInteractive: Boolean?,
        phoneInteractive: Boolean?,
        sleepsWithPhone: Boolean,
        wokenForWindows: Boolean,
    ): Boolean = displayInteractive == false || (sleepsWithPhone && wokenForWindows && phoneInteractive == false)

    /**
     * Whether a new window wakes the phone before its app starts: an app
     * doesn't come up on a display that's asleep, so a window opened on a
     * locked phone with its screen off stayed empty (#1221). Asleep as for
     * input ([asleep]), so on HyperOS a phone that's asleep is woken for a
     * new window even though one only watched never wakes it. A window on a
     * plain display ([plainDisplay]) woke the phone when its display was made.
     */
    fun wakeToStart(
        displayInteractive: Boolean?,
        phoneInteractive: Boolean?,
        sleepsWithPhone: Boolean,
        plainDisplay: Boolean,
    ): Boolean = !plainDisplay && asleep(displayInteractive, phoneInteractive, sleepsWithPhone)

    /**
     * Whether the phone's own screen counts as used now: only while it was
     * woken for windows and is kept dark. Otherwise it would time out between
     * taps, and that would look like its power button being pressed.
     */
    fun keepPhoneActive(wokenForWindows: Boolean, screenTurnedOff: Boolean): Boolean = wokenForWindows && screenTurnedOff

    /** What input starting on a window does first about a screen dimmed for want of use ([undim]). */
    enum class Undim {
        /** Nothing: it counted as a touch a moment ago, so the screens are still lit. */
        NONE,

        /** Counts as a touch, and goes on at once: no screen dims this soon after one. */
        TOUCH,

        /** Counts as a touch, then waits [UNDIM_SETTLE_MS] for a screen that may have dimmed to light up. */
        TOUCH_AND_SETTLE,
    }

    /**
     * Input that starts on a window at [now] (uptime) counts as a touch on its
     * screens first, [lastTouch] being when it last did (null: not yet). A
     * window kept open counts as used, but not as touched, so the phone's
     * screen dims after its timeout and stays dim; there, the first touch only
     * lit it up again and the click was lost (#528). At most once a second,
     * and only the first after a pause waits for the screen.
     */
    fun undim(now: Long, lastTouch: Long?): Undim {
        val since = if (lastTouch == null) Long.MAX_VALUE else now - lastTouch
        return when {
            since < UNDIM_REPEAT_MS -> Undim.NONE
            since < NO_DIM_BEFORE_MS -> Undim.TOUCH
            else -> Undim.TOUCH_AND_SETTLE
        }
    }

    /** How often input to a window counts as a touch, at most. */
    const val UNDIM_REPEAT_MS = 1_000L

    /**
     * How soon after a touch no screen can have dimmed yet: Android's shortest
     * screen timeout is 15 seconds, dimmed for at most its last fifth.
     */
    const val NO_DIM_BEFORE_MS = 5_000L

    /** How long input waits for a screen that may have dimmed to light up again. */
    const val UNDIM_SETTLE_MS = 50L

    /**
     * Whether a motion event with [actionMasked] starts input that needs the
     * window awake: a touch going down, a wheel scroll, or a gamepad's sticks
     * and triggers ([joystick]). Not each move of a drag, which follows a down.
     */
    fun startsInput(actionMasked: Int, joystick: Boolean): Boolean =
        actionMasked == MotionEvent.ACTION_DOWN || actionMasked == MotionEvent.ACTION_SCROLL || joystick

    /**
     * Whether this phone runs HyperOS or MIUI, by the system properties only
     * they set ([property] reads one, null or blank when unset). Not by the
     * maker: a Xiaomi phone on another ROM (LineageOS, say) doesn't do this.
     */
    fun windowsSleepWithPhone(property: (String) -> String?): Boolean =
        XIAOMI_ROM_PROPERTIES.any { !property(it).isNullOrBlank() }

    /** [windowsSleepWithPhone] for this phone, asked once. */
    val sleepsWithPhone: Boolean by lazy { windowsSleepWithPhone(::systemProperty) }

    /** HyperOS's version (`OS2.0`) and MIUI's (`V140`). */
    private val XIAOMI_ROM_PROPERTIES = listOf("ro.mi.os.version.name", "ro.miui.ui.version.name")

    @SuppressLint("PrivateApi")
    private fun systemProperty(name: String): String? = runCatching {
        Class.forName("android.os.SystemProperties").getMethod("get", String::class.java).invoke(null, name) as? String
    }.getOrNull()
}
