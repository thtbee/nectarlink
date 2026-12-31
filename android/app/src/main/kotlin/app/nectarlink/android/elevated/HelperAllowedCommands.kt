// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import app.nectarlink.android.elevated.InputServer.PKG
import app.nectarlink.android.elevated.InputServer.digitsToLong

/**
 * The shell commands the app may run through the helper: those for `C`
 * ([isAllowedCommand]), and what turning Elevated off gives back, for `CW`
 * ([isGiveBackCommand]). `CW` also takes two named where it's read, in [InputServer]:
 * [COMPILE_APP_COMMAND] and [KeepUnfrozen.GIVE_BACK]. What a PC asks for one of the
 * phone's apps (`MANAGE`) is checked in [InputServer.manageAnswer].
 */
internal object HelperAllowedCommands {
    /** The only fixed shell commands the app may run through the helper. */
    private val allowedCommands = setOf(
        "cmd statusbar expand-notifications",
        "svc wifi enable",
        "svc wifi disable",
        "svc bluetooth enable",
        "svc bluetooth disable",
        // Location from the PC (#746): Android 11+, and the setting before that.
        *locationCommands(true).toTypedArray(),
        *locationCommands(false).toTypedArray(),
        // Automatic brightness from the PC (#1447).
        autoBrightnessCommand(true),
        autoBrightnessCommand(false),
        "hotspot on",
        "hotspot off",
    ) + if (app.nectarlink.android.BuildConfig.BANKING_PAUSE) {
        // Pause for banking apps: seeing which app is in front (not in the build without it).
        setOf("appops set $PKG GET_USAGE_STATS allow")
    } else {
        emptySet()
    } + if (app.nectarlink.android.BuildConfig.PLAY) {
        // The Play build's Elevated gives itself the secure settings only when the user turns
        // on what writes them (Wireless debugging back on, Assist on demand, banking pause),
        // and gives them back once nothing needs them; and the camera or microphone always
        // waits for a tap on the phone there.
        setOf(SECURE_SETTINGS_GRANT, SECURE_SETTINGS_REVOKE)
    } else {
        // Start without asking: the camera or microphone a chosen PC asked for.
        setOf(app.nectarlink.android.service.PcAutoStart.OPEN_COMMAND)
    }

    /**
     * The app's notification listener, by its class name (the same in every build), which
     * [listenerReconnectCommands] turns off and on.
     */
    internal const val LISTENER = "app.nectarlink.android.notifications.NotificationListener"

    /**
     * `notification-listener reconnect <user>`: NectarLink's own notification access
     * off and on again for that Android user, as the user does in Android's settings
     * (#1625). Some phones (HyperOS 3) keep the access granted but never connect the
     * listener, and Android counts it as bound: asking it to bind again does nothing.
     */
    private const val LISTENER_RECONNECT_PREFIX = "notification-listener reconnect "

    /** The [LISTENER_RECONNECT_PREFIX] line for Android user [user]. */
    internal fun listenerReconnectCommand(user: Int): String = "$LISTENER_RECONNECT_PREFIX$user"

    /** The Android user a [listenerReconnectCommand] line is for, or null when [cmd] is anything else. */
    internal fun listenerReconnectUser(cmd: String): Int? {
        if (!cmd.startsWith(LISTENER_RECONNECT_PREFIX)) return null
        val user = cmd.removePrefix(LISTENER_RECONNECT_PREFIX)
        return user.takeIf { it.length in 1..9 && it.all { c -> c in '0'..'9' } }?.toIntOrNull()
    }

    /**
     * What [listenerReconnectCommand] runs for Android user [user]: off, then on, both with
     * the user, so a work profile's NectarLink changes its own access and not the
     * personal one's (`cmd notification` takes the user from Android 10).
     */
    internal fun listenerReconnectCommands(user: Int): List<Array<String>> {
        val component = "$PKG/$LISTENER"
        return listOf(
            arrayOf("cmd", "notification", "disallow_listener", component, user.toString()),
            arrayOf("cmd", "notification", "allow_listener", component, user.toString()),
        )
    }

    /** NectarLink granting itself WRITE_SECURE_SETTINGS through the helper (the Play build). */
    internal const val SECURE_SETTINGS_GRANT = "pm grant $PKG android.permission.WRITE_SECURE_SETTINGS"

    /** NectarLink giving WRITE_SECURE_SETTINGS back once nothing it does needs it (the Play build). */
    internal const val SECURE_SETTINGS_REVOKE = "pm revoke $PKG android.permission.WRITE_SECURE_SETTINGS"

    /**
     * The commands that turn location on or off, newest Android's first: the
     * location service's own (Android 11+), then the setting it keeps.
     */
    internal fun locationCommands(on: Boolean): List<String> = listOf(
        "cmd location set-location-enabled $on",
        // Settings.Secure.LOCATION_MODE: 3 is on (high accuracy), 0 off.
        "settings put secure location_mode ${if (on) 3 else 0}",
    )

    /** The command that turns automatic brightness on or off. */
    internal fun autoBrightnessCommand(on: Boolean): String =
        "settings put system screen_brightness_mode ${if (on) 1 else 0}"

    /**
     * The command that sets the ring, notification or alarm volume ([stream]) to step
     * [index], for a phone that ignores the app's own request (#1447).
     */
    internal fun volumeCommand(stream: Int, index: Int): String = "media volume --stream $stream --set $index"

    /** [volumeCommand] for `AudioManager`'s STREAM_RING (2), STREAM_ALARM (4) and STREAM_NOTIFICATION (5) only. */
    private val VOLUME_COMMAND = Regex("media volume --stream [245] --set [0-9]{1,3}")

    internal const val BRIGHTNESS_PREFIX = "settings put system screen_brightness "
    // Rotate from the PC (#473): held while mirrored, then put back.
    private const val AUTO_ROTATE_PREFIX = "settings put system accelerometer_rotation "
    private const val ROTATION_PREFIX = "settings put system user_rotation "

    /**
     * Whether the app may run [cmd] through the helper: one of [allowedCommands],
     * a screen brightness, a ring, notification or alarm volume ([volumeCommand]), the screen's
     * rotation, or NectarLink's own notification access off and on ([listenerReconnectCommand]).
     * Apps are uninstalled through [InputServer.manageAnswer] only, which names the user.
     */
    internal fun isAllowedCommand(cmd: String): Boolean {
        if (cmd in allowedCommands) return true
        if (listenerReconnectUser(cmd) != null) return true
        if (VOLUME_COMMAND.matches(cmd)) return true
        if (cmd.startsWith(BRIGHTNESS_PREFIX)) {
            val v = cmd.removePrefix(BRIGHTNESS_PREFIX).toIntOrNull()
            return v != null && v in 0..255
        }
        if (cmd.startsWith(AUTO_ROTATE_PREFIX)) {
            return cmd.removePrefix(AUTO_ROTATE_PREFIX) in setOf("0", "1")
        }
        if (cmd.startsWith(ROTATION_PREFIX)) {
            return cmd.removePrefix(ROTATION_PREFIX) in setOf("0", "1", "2", "3")
        }
        return false
    }

    /**
     * `<seq> <command>`: a command the app waits on (`CW`, turning Elevated off), or null
     * when it's anything else. The helper runs it only when it's one of [GiveBack.allowed].
     */
    internal fun parseAckedCommand(rest: String): Pair<Long, String>? {
        val (seq, cmd) = rest.split(' ', limit = 2).takeIf { it.size == 2 && it[1].isNotEmpty() } ?: return null
        return (digitsToLong(seq) ?: return null) to cmd
    }

    /** Whether the helper runs [cmd] for `CW`: only what turning Elevated off gives back. */
    internal fun isGiveBackCommand(cmd: String): Boolean = cmd in giveBackCommands

    private val giveBackCommands by lazy { GiveBack.allowed(PKG) }
}
