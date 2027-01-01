// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Activity
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import app.nectarlink.android.ui.finishOverlay

/**
 * The questions about a PC that are on the phone's screen, so that one goes when it's answered
 * elsewhere, when its PC gives up, or when it's too old for that PC to still wait.
 */
internal object OpenQuestions {
    /** How long a question stays, on the screen and as a notification. */
    const val STAYS_MS = 2 * 60 * 1000L

    private val open = HashMap<String, MutableSet<Activity>>()
    private val main by lazy { Handler(Looper.getMainLooper()) }

    /** [activity] shows [question], asked at [askedAt], instead of any before it. False when that's too long ago. */
    fun opened(question: String, activity: Activity, askedAt: Long): Boolean {
        val left = askedAt + STAYS_MS - SystemClock.elapsedRealtime()
        if (left <= 0) return false
        synchronized(open) { open.getOrPut(question, ::mutableSetOf) += activity }
        close(question, except = activity)
        main.postDelayed({ if (synchronized(open) { open[question]?.contains(activity) == true }) activity.finishOverlay() }, left)
        return true
    }

    fun gone(question: String, activity: Activity) {
        synchronized(open) {
            open[question]?.remove(activity)
            if (open[question].isNullOrEmpty()) open -= question
        }
    }

    /** Whether [question] is on the screen in a way that [matches]. */
    fun any(question: String, matches: (Activity) -> Boolean): Boolean =
        synchronized(open) { open[question].orEmpty().toList() }.any(matches)

    /** Takes [question] off the screen without an answer. */
    fun close(question: String, except: Activity? = null) {
        val others = synchronized(open) { open[question].orEmpty().filter { it !== except } }
        others.forEach { it.runOnUiThread { if (!it.isFinishing) it.finishOverlay() } }
    }
}
