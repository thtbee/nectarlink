// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.annotation.SuppressLint
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.Resources
import android.os.Build
import android.provider.Settings
import android.util.Log
import app.nectarlink.android.mirror.WindowShape

/**
 * The phone's desktop in a window on a PC: Samsung DeX, or Android's own desktop mode. The phone
 * is asked whether it has one, by what it says of itself and never by its name. That it really
 * comes up on a display of ours only shows once it's opened ([DesktopDisplay]).
 */
internal object DesktopMode {
    /** Stands for the desktop where a window's app is named (`mirror.start`); no app has this name. */
    const val APP = "app.nectarlink.desktop"

    /** Android's desktop mode on other displays, which Samsung's builds on since the same version. */
    const val MIN_SDK = 36

    // Why it ended, for the PC to say in its own words (`mirror.stop`).
    /** Android doesn't open apps as windows on it. */
    const val NO_WINDOWS = "desktop_no_windows"
    /** The phone put no desktop on it. */
    const val NO_HOME = "desktop_no_home"
    /** Android refused the display. */
    const val NO_DISPLAY = "desktop_no_display"
    /** Nothing came up on a locked phone. */
    const val LOCKED = "desktop_locked"
    /** It was there and is gone, and the apps on it with it. */
    const val CLOSED = "desktop_closed"

    /** What a phone says of itself: whether apps can be [freeform] windows, and whose desktop it has. */
    data class Phone(val sdk: Int, val freeform: Boolean, val android: Boolean, val samsung: Boolean)

    fun offered(phone: Phone): Boolean =
        phone.sdk >= MIN_SDK && (phone.samsung || (phone.android && phone.freeform))

    @Volatile private var asked: Phone? = null

    /** This phone's answers, asked for once: they're part of its system. */
    fun of(context: Context): Phone = asked ?: ask(context).also {
        asked = it
        // For the report of a phone that has a desktop and isn't offered, or the other way round.
        Log.i("DesktopMode", "desktop in a window: offered=${offered(it)} $it")
    }

    @SuppressLint("WrongConstant") // Samsung's service.
    internal fun ask(context: Context): Phone {
        if (Build.VERSION.SDK_INT < MIN_SDK) return Phone(Build.VERSION.SDK_INT, freeform = false, android = false, samsung = false)
        return Phone(
            sdk = Build.VERSION.SDK_INT,
            freeform = context.packageManager.hasSystemFeature(PackageManager.FEATURE_FREEFORM_WINDOW_MANAGEMENT) ||
                Settings.Global.getInt(context.contentResolver, "enable_freeform_support", 0) != 0,
            android = systemSays("config_isDesktopModeSupported"),
            samsung = runCatching { context.getSystemService("desktopmode") }.getOrNull() != null,
        )
    }

    /** One of Android's own yes or no settings of the phone's maker; false where there's none. */
    @SuppressLint("DiscouragedApi") // Not among the public ones.
    private fun systemSays(name: String): Boolean = runCatching {
        val system = Resources.getSystem()
        val id = system.getIdentifier(name, "bool", "android")
        id != 0 && system.getBoolean(id)
    }.getOrDefault(false)

    private const val FIRST_WIDTH = 1600
    private const val FIRST_HEIGHT = 1000
    private const val FIRST_DPI = 160

    /** The size and density it starts at within [maxSize], as a PC's monitor has them; its window then asks for its own. */
    fun firstSize(maxSize: Int): Triple<Int, Int, Int> {
        val (width, height) = WindowShape.exact(FIRST_WIDTH, FIRST_HEIGHT, maxSize)
        return Triple(width, height, WindowShape.resizeDpi(FIRST_WIDTH, FIRST_HEIGHT, maxSize, FIRST_DPI, FIRST_DPI, 100))
    }
}
