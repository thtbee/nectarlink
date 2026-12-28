// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.core.MirrorInputEvent
import app.nectarlink.core.TouchPhase

/**
 * Where an app is installed or gets more than it had, and where this phone is set up: app
 * stores, Android's installer, its permission questions and its Settings. A phone or tablet that
 * sees this phone's screen (#1775) doesn't tap or type on them; whoever holds this phone does.
 * Leaving them works.
 *
 * Plain data in and out: Assist ([InputService]) and the Elevated helper each say what's in front.
 */
internal object GuardedScreens {
    /** Installers, and what asks for permissions. Makers name theirs alike. */
    private val PACKAGE_ENDS = listOf(".packageinstaller", ".permissioncontroller")

    /**
     * The names are from makers' own lists of what they preinstall (the Universal Android
     * Debloater's), F-Droid's pages for its clients, and [app.nectarlink.android.core.BackgroundAccess].
     */
    private val PACKAGES = setOf(
        // Android's Settings, and what makers keep beside it.
        "com.android.settings",
        "com.android.settings.intelligence",
        "com.google.android.settings.intelligence",
        "com.samsung.accessibility",
        "com.sec.android.easysettings",
        "com.samsung.android.lool",
        "com.samsung.android.sm",
        "com.samsung.android.sm_cn",
        "com.xiaomi.misettings",
        "com.miui.securitycenter",
        "com.lbe.security.miui",
        "com.coloros.safecenter",
        "com.coloros.securitypermission",
        "com.coloros.phonemanager",
        "com.coloros.simsettings",
        "com.coloros.wirelesssettings",
        "com.oplus.safecenter",
        "com.oplus.securitypermission",
        "com.oplus.phonemanager",
        "com.oplus.wirelesssettings",
        "com.oneplus.security",
        "com.vivo.permissionmanager",
        "com.vivo.safecenter",
        "com.iqoo.secure",
        "com.huawei.systemmanager",
        "com.hihonor.systemmanager",
        "com.transsion.phonemanager",
        "com.transsion.phonemaster",
        "com.android.vpndialogs",
        "com.android.certinstaller",
        "com.android.managedprovisioning",
        // App stores.
        "com.android.vending",
        "com.sec.android.app.samsungapps",
        "com.xiaomi.mipicks",
        "com.xiaomi.market",
        "com.heytap.market",
        "com.oppo.market",
        "com.bbk.appstore",
        "com.vivo.appstore",
        "com.huawei.appmarket",
        "com.hihonor.appmarket",
        "com.transsnet.store",
        "com.lenovo.leos.appstore",
        "com.meizu.mstore",
        "cn.nubia.neostore",
        "com.amazon.venezia",
        "ru.vk.store",
        "org.fdroid.fdroid",
        "org.fdroid.basic",
        "com.aurora.store",
        "com.machiav3lli.fdroid",
        "com.looker.droidify",
        "dev.imranr.obtainium",
        "dev.imranr.obtainium.fdroid",
    )

    /** Questions of Android's system screens, by a part of their name. The rest of those stays open. */
    private val SYSTEM_QUESTIONS = listOf("Permission", "UsbDebugging", "WifiDebugging", "WirelessDebugging")
    private const val SYSTEM_SCREENS = "com.android.systemui"

    /** Whether [pkg]'s screen [page] (an activity's class, null when unknown) is one of them. */
    fun guards(pkg: String?, page: String?): Boolean {
        if (pkg == null) return false
        if (pkg in PACKAGES || PACKAGE_ENDS.any { pkg.endsWith(it) }) return true
        if (pkg != SYSTEM_SCREENS || page == null) return false
        val name = page.substringAfterLast('.')
        return SYSTEM_QUESTIONS.any { it in name }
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
