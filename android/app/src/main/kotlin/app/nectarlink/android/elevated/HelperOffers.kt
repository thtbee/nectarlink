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
     * App windows that go on with what the app has open on the phone, and give it back: through
     * the helper, which moves the app, from Android 12 ([OpenOnPhone]).
     */
    fun appContinue(connected: Boolean, sdk: Int): Boolean = connected && sdk >= OpenOnPhone.MIN_SDK

    /**
     * The phone's desktop in a window: through the helper, with a [mouse] that is one, as the
     * desktop's windows and menus need, where the [phone] says it has a desktop ([DesktopMode]).
     */
    fun desktop(connected: Boolean, mouse: Boolean, phone: DesktopMode.Phone): Boolean =
        connected && mouse && DesktopMode.offered(phone)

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

    /** The helper's line for an app window: [line] with whose app it is and how to open it, where there's something to say. */
    fun windowLine(line: String, userId: Int, continues: Boolean, unlessInFront: Boolean): String {
        val how = listOfNotNull(
            InputServer.CONTINUE.takeIf { continues },
            InputServer.UNLESS_IN_FRONT.takeIf { unlessInFront },
        )
        return if (userId > 0 || how.isNotEmpty()) (listOf(line, userId.toString()) + how).joinToString(" ") else line
    }

    /**
     * Whether [line] can go to the helper as one command. A line break would
     * split it, so it's refused, and that's not the helper going away.
     */
    fun sendable(line: String): Boolean = '\r' !in line && '\n' !in line
}
