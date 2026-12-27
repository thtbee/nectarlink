// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import app.nectarlink.android.ui.Preferences

/**
 * The Stop button in Android's list of active apps (Android 13 and later). It ends the app
 * without telling it, and without Force stop's mark: Android itself starts the app again a moment
 * later for its notification listener, and the Elevated helper would too. So a new process looks
 * at how the last one ended, and after Stop it stays off as after Quit, until the user opens
 * NectarLink, shares to it, or taps one of its tiles or widgets. What starts it without the user
 * doesn't count: a restart, an update, a PC nearby, or a PC on the cable, which asks again every
 * few seconds, also when the cable was in all along.
 */
internal object AndroidStop {
    /** Looks once, as the process starts and before anything reads whether NectarLink is quit. */
    fun noteAtStart(context: Context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        val last = runCatching {
            context.getSystemService(ActivityManager::class.java)
                ?.getHistoricalProcessExitReasons(context.packageName, 0, EXITS)
                ?.firstOrNull { it.processName == context.packageName }
        }.getOrNull() ?: return
        if (isStop(last.reason, last.description)) Preferences.noteAndroidStop(context, last.timestamp)
    }

    /**
     * Whether an exit is that button's. `REASON_USER_REQUESTED` alone isn't enough: a swipe from
     * Recents, Force stop and some makers' battery savers have it too. Android 13 describes this
     * one as "fully stop <package>/<user> by user request", and 14 and later put "[STOP APP]"
     * before that. Anything else is taken as the phone's doing, and NectarLink comes back.
     */
    internal fun isStop(reason: Int, description: String?): Boolean =
        reason == ApplicationExitInfo.REASON_USER_REQUESTED && description != null &&
            (description.startsWith("[STOP APP]") || description.startsWith("fully stop "))

    /** Enough to get past the exits of other processes under the app's name (a WebView's). */
    private const val EXITS = 5
}
