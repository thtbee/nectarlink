// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import androidx.annotation.RequiresApi
import app.nectarlink.android.ui.Preferences
import kotlinx.coroutines.delay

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
    /**
     * Looks as the process starts and before anything reads whether NectarLink is quit. When the
     * newest exit was, for [notedLater]; 0 for none.
     */
    fun noteAtStart(context: Context): Long {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return 0
        val last = newest(context) ?: return 0
        if (isStop(last.reason, last.description)) Preferences.noteAndroidStop(context, last.timestamp)
        return last.timestamp
    }

    /**
     * The new process can be there before Android has noted how the old one ended. Looks again
     * [after] a moment for an exit newer than [before], and whether NectarLink is quit from now on.
     * Not once the user is back ([opened]).
     */
    suspend fun notedLater(context: Context, before: Long, after: List<Long> = LOOK_AGAIN_MS, opened: () -> Boolean): Boolean {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
        for (wait in after) {
            delay(wait)
            if (opened() || Preferences.isAppQuit(context)) return false
            val last = newest(context) ?: continue
            if (last.timestamp <= before) continue
            if (!isStop(last.reason, last.description)) return false
            Preferences.noteAndroidStop(context, last.timestamp)
            return Preferences.isAppQuit(context)
        }
        return false
    }

    /** How the app's last process ended, as far as Android has noted it. */
    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun newest(context: Context): ApplicationExitInfo? = runCatching {
        context.getSystemService(ActivityManager::class.java)
            ?.getHistoricalProcessExitReasons(context.packageName, 0, EXITS)
            ?.firstOrNull { it.processName == context.packageName }
    }.getOrNull()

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

    /** When [notedLater] looks: after 2 seconds, and 8 more. */
    private val LOOK_AGAIN_MS = listOf(2_000L, 8_000L)
}
