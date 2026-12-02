// SPDX-License-Identifier: GPL-3.0-or-later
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
 * Even there the phone is woken only when a touch, scroll or gamepad goes to
 * a window, not while one is only watched, and that input waits for the wake
 * so it isn't lost. While it's woken for windows its own screen counts as
 * used, so it doesn't time out and go back to sleep between taps.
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
     * Whether the phone's own screen counts as used now: only while it was
     * woken for windows and is kept dark. Otherwise it would time out between
     * taps, and that would look like its power button being pressed.
     */
    fun keepPhoneActive(wokenForWindows: Boolean, screenTurnedOff: Boolean): Boolean = wokenForWindows && screenTurnedOff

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
