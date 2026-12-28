// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase

/**
 * Android's own screens that give an app more than it had: installing one, its permissions, and
 * the "allow this app to" pages in Android's Settings. A phone or tablet that sees this phone's
 * screen (#1775) doesn't tap or type on them; whoever holds this phone does. The rest of
 * Android's Settings stays open to it, for helping someone with them.
 *
 * Plain data in and out: Assist ([InputService]) and the Elevated helper each say what's in front.
 */
internal object GuardedScreens {
    /** Installers, and what asks for permissions. Makers name theirs alike. */
    private val PACKAGE_ENDS = listOf(".packageinstaller", ".permissioncontroller")

    /** Makers' own screens for the same, whatever they're called. */
    private val PACKAGES = setOf(
        "com.miui.securitycenter",
        "com.lbe.security.miui",
        "com.coloros.safecenter",
        "com.oplus.safecenter",
        "com.oplus.securitypermission",
        "com.vivo.permissionmanager",
        "com.iqoo.secure",
        "com.huawei.systemmanager",
        "com.hihonor.systemmanager",
        "com.android.vpndialogs",
        "com.android.certinstaller",
    )

    /** Pages with these in their name, in Android's Settings and its system screens. */
    private val PAGES = listOf(
        "Permission",
        "SpecialAccess",
        "SpecialAppAccess",
        "OverlaySettings",
        "ExternalSources",
        "UnknownSources",
        "UsageAccess",
        "WriteSettings",
        "ExternalStorage",
        "AllFilesAccess",
        "NotificationAccess",
        "ZenAccess",
        "InteractAcrossProfiles",
        "AlarmsAndReminders",
        "MediaManagement",
        "PremiumSms",
        "DeviceAdmin",
        "Accessibility",
        "CredentialProvider",
        "UsbDebugging",
        "WirelessDebugging",
        "WifiDebugging",
    )
    private val PAGE_OWNERS = setOf("com.android.settings", "com.android.systemui")

    /** Whether [pkg]'s screen [page] (an activity's class, null when unknown) is one of them. */
    fun guards(pkg: String?, page: String?): Boolean {
        if (pkg == null) return false
        if (pkg in PACKAGES || PACKAGE_ENDS.any { pkg.endsWith(it) }) return true
        if (pkg !in PAGE_OWNERS || page == null) return false
        val name = page.substringAfterLast('.')
        return PAGES.any { it in name }
    }

    /** Whether [input] presses or types something, so what's in front matters. A finger that moves or lifts began earlier. */
    fun matters(input: MirrorInputEvent): Boolean = when (input) {
        is MirrorInputEvent.Touch -> input.action == TouchPhase.DOWN
        is MirrorInputEvent.Key -> !PcInput.leaves(input)
        else -> true
    }

    private val LEAVING_KEYCODES = setOf(
        android.view.KeyEvent.KEYCODE_BACK,
        android.view.KeyEvent.KEYCODE_HOME,
        android.view.KeyEvent.KEYCODE_APP_SWITCH,
    )

    /** The same for a [line] to the helper (`InputServer`). */
    fun matters(line: String): Boolean {
        val parts = line.split(' ')
        return when (parts[0]) {
            "M", "U" -> false
            "MT" -> parts.getOrNull(2) == "D"
            "K" -> parts.getOrNull(1)?.toIntOrNull() !in LEAVING_KEYCODES
            else -> true
        }
    }
}
