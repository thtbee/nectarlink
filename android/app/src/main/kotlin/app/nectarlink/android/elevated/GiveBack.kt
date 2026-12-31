// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

/**
 * What turning Elevated off gives back ([Elevated.forget]): every grant and app-op the
 * shell gave NectarLink as Elevated started (`Elevated.grants`, [InputServer.startGrants])
 * or later (`Elevated.grantSecureSettings`, `Elevated.grantUsageAccess`), set back to
 * Android's rule while the helper still runs. Not on an ordinary stop or restart.
 */
internal object GiveBack {
    /**
     * A grant the user can also give in Android's settings. Elevated notes the ones it
     * gave ([key], saved by `Elevated`), and gives back only those: what the user gave
     * themselves before stays.
     */
    enum class Shared(val key: String) {
        DoNotDisturb("dnd"),
        WriteSettings("write_settings"),
        UsageAccess("usage_access"),

        /** Not one of [commands]: it goes after them all ([USB_DEBUGGING_OFF]). */
        UsbDebugging("usb_debugging"),
    }

    /**
     * USB debugging off again, where the user turned it on through Elevated's switch
     * (`Elevated.setUsbDebugging`). With Wireless debugging off too, Android then stops adbd
     * and the helper with it, so nothing can come after.
     */
    const val USB_DEBUGGING_OFF = "settings put global adb_enabled 0"

    /**
     * The shell commands that give it back, on Android [sdk], with [given] the [Shared.key]s
     * Elevated noted. WRITE_SECURE_SETTINGS last. Each is one word per argument, as the
     * helper runs it (`CW`).
     */
    fun commands(pkg: String, sdk: Int, given: Set<String>): List<String> = buildList {
        if (sdk >= android.os.Build.VERSION_CODES.S) add("appops set $pkg MANAGE_ONGOING_CALLS default")
        // The GitHub and F-Droid builds' sensitive-notification access, by the lowercase
        // name the Play build already resets it with (InputServer.SENSITIVE_RESET).
        if (sdk >= android.os.Build.VERSION_CODES.VANILLA_ICE_CREAM) {
            add("appops set $pkg android:receive_sensitive_notifications default")
        }
        add("appops set $pkg READ_CLIPBOARD_IN_BACKGROUND default")
        add("appops set $pkg PROJECT_MEDIA default")
        if (Shared.WriteSettings.key in given) add("appops set $pkg WRITE_SETTINGS default")
        if (Shared.UsageAccess.key in given) add("appops set $pkg GET_USAGE_STATS default")
        if (Shared.DoNotDisturb.key in given) add("cmd notification disallow_dnd $pkg")
        add("pm revoke $pkg android.permission.WRITE_SECURE_SETTINGS")
    }

    /** Every command [commands] may give and [USB_DEBUGGING_OFF], the only ones the helper runs for `CW`. */
    fun allowed(pkg: String): Set<String> =
        commands(pkg, Int.MAX_VALUE, Shared.entries.map { it.key }.toSet()).toSet() + USB_DEBUGGING_OFF
}
