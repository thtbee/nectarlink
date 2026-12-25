// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * What the shell helper lets the phone offer a PC, from whether the app is
 * connected to it now: both where it listens (its port and token) and the
 * line the app writes its commands on. One without the other is a helper
 * that went away, and offers nothing.
 *
 * Before #528 the port and token outlived the helper, so a phone whose
 * Elevated stopped still offered looking after its apps (#762) while app
 * windows, which go by the open line, were gone. A PC then listed the apps
 * and a tap on one opened its menu instead of the app.
 */
internal object HelperOffers {
    /** Whether the helper is running and connected: its port and token known, and its line open. */
    fun connected(hasPort: Boolean, hasLine: Boolean): Boolean = hasPort && hasLine

    /** Listing and opening apps of the phone's other profiles (#841). */
    fun appProfiles(connected: Boolean): Boolean = connected

    /**
     * Looking after the phone's apps from a PC (#762): not in the Play build,
     * and only for the phone's main user, whose apps the helper acts on.
     */
    fun appManage(play: Boolean, connected: Boolean, mainUser: Boolean): Boolean = !play && connected && mainUser

    /**
     * Touching the phone lights its screen while it's dark for a PC (#1424):
     * the helper is [connected] and said it can read the phone's touchscreen
     * ([helperSaid]), and it's the helper that turns the screen off, not the
     * system service ([serviceDarkens]). Never in the Play build, whose helper
     * doesn't read the phone's input devices: Play Protect takes that for a
     * keylogger.
     */
    fun screenPickup(play: Boolean, connected: Boolean, helperSaid: Boolean, serviceDarkens: Boolean): Boolean =
        !play && connected && helperSaid && !serviceDarkens

    /**
     * Whether [line] can go to the helper as one command. A line break would
     * split it, so it's refused, and that's not the helper going away.
     */
    fun sendable(line: String): Boolean = '\r' !in line && '\n' !in line
}
