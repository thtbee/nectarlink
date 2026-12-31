// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.content.Context
import android.content.pm.ApplicationInfo
import androidx.core.content.edit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Whether a PC's wheel and touchpad scroll this phone's apps as a finger does ([WheelFinger]).
 * Off by default: Android's own wheel is smoother in apps (#1857).
 */
internal object WheelAsFinger {
    const val PREFS = "wheel_as_finger"
    const val ENABLED = "enabled"

    @Volatile private var current: MutableStateFlow<Boolean>? = null

    private fun prefs(context: Context) = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun flow(context: Context): MutableStateFlow<Boolean> = current ?: synchronized(this) {
        current ?: MutableStateFlow(prefs(context).getBoolean(ENABLED, false)).also { current = it }
    }

    fun enabled(context: Context): StateFlow<Boolean> = flow(context).asStateFlow()

    fun isOn(context: Context): Boolean = flow(context).value

    /** The switch in Settings › Screen and control. */
    fun set(context: Context, on: Boolean) {
        prefs(context).edit { putBoolean(ENABLED, on) }
        flow(context).value = on
    }

    /** Whether [pkg] says it's a game. One that can't be looked up (a work profile's own) isn't. */
    fun isGame(context: Context, pkg: String): Boolean = runCatching {
        context.packageManager.getApplicationInfo(pkg, 0).category == ApplicationInfo.CATEGORY_GAME
    }.getOrDefault(false)
}
