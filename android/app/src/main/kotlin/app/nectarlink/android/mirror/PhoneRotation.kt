// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.util.Log
import androidx.core.content.edit
import app.nectarlink.android.elevated.Elevated

/**
 * The phone's rotation while a PC turns the mirrored screen (#473), which means auto-rotate
 * off and a rotation of the PC's choice. What to give back is kept on disk until it's really
 * back, as [PhoneQuiet] does with the volume: the app, or Elevated, may be gone before the
 * mirror ends, and the phone would stay sideways, also after a restart.
 */
internal object PhoneRotation {
    private const val TAG = "PhoneRotation"
    private const val PREFS = "phone_rotation"
    private const val KEY_AUTO = "auto"
    private const val KEY_ROTATION = "rotation"
    private const val AUTO = Settings.System.ACCELEROMETER_ROTATION
    private const val ROTATION = Settings.System.USER_ROTATION

    /** How long a setting written by the Elevated helper may take to show. */
    private const val SETTLES_MS = 1_500L

    /** A PC holds it now, so nothing goes back. */
    @Volatile private var held = false

    /** Holds the screen in landscape or portrait. [write] sets one of the system's settings. */
    @Synchronized
    fun hold(context: Context, landscape: Boolean, write: (String, Int) -> Boolean = writer(context)) {
        held = true
        val prefs = prefs(context)
        if (!prefs.contains(KEY_AUTO)) {
            prefs.edit(commit = true) {
                putInt(KEY_AUTO, read(context, AUTO, 1))
                putInt(KEY_ROTATION, read(context, ROTATION, 0))
            }
        }
        write(AUTO, 0)
        write(ROTATION, if (landscape) 1 else 0)
    }

    /** The mirror ended: the phone's own rotation takes over again. */
    @Synchronized
    fun release(context: Context, write: (String, Int) -> Boolean = writer(context)) {
        held = false
        giveBack(context, write)
    }

    /**
     * Gives back what a PC changed, now or before the app or Elevated last stopped. What
     * can't be written yet stays noted, for the next app start or Elevated's return.
     */
    @Synchronized
    fun giveBack(context: Context, write: (String, Int) -> Boolean = writer(context)) {
        if (held || !prefs(context).contains(KEY_AUTO)) return
        // The user turned auto-rotate on again meanwhile: theirs stays.
        if (isBack(context) || read(context, AUTO, 0) != 0) return forget(context)
        val prefs = prefs(context)
        write(ROTATION, prefs.getInt(KEY_ROTATION, 0).coerceIn(0, 3))
        write(AUTO, if (prefs.getInt(KEY_AUTO, 1) != 0) 1 else 0)
        if (isBack(context)) return forget(context)
        // The helper only took the commands; whether they worked shows in a moment.
        val app = context.applicationContext
        Handler(Looper.getMainLooper()).postDelayed({ forgetIfBack(app) }, SETTLES_MS)
    }

    @Synchronized
    private fun forgetIfBack(context: Context) {
        if (held || !prefs(context).contains(KEY_AUTO)) return
        if (isBack(context)) forget(context) else Log.w(TAG, "the phone's rotation isn't back yet")
    }

    private fun isBack(context: Context): Boolean {
        val prefs = prefs(context)
        val auto = prefs.getInt(KEY_AUTO, 1)
        // With auto-rotate on, the fixed rotation doesn't matter.
        return (read(context, AUTO, 0) != 0) == (auto != 0) &&
            (auto != 0 || read(context, ROTATION, 0) == prefs.getInt(KEY_ROTATION, 0))
    }

    private fun forget(context: Context) = prefs(context).edit(commit = true) { clear() }

    private fun read(context: Context, name: String, usual: Int): Int =
        Settings.System.getInt(context.contentResolver, name, usual)

    /** Straight to the setting when NectarLink may change it, else through Elevated. */
    private fun writer(context: Context): (String, Int) -> Boolean = { name, value ->
        val direct = Settings.System.canWrite(context) &&
            runCatching { Settings.System.putInt(context.contentResolver, name, value) }.getOrDefault(false)
        direct || Elevated.runCommand("settings put system $name $value")
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
}
