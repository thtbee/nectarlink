// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.app.NotificationManager

/**
 * Whether the phone's Do Not Disturb keeps an incoming call from ringing
 * (#1058). PCs that follow the phone's Do Not Disturb show no pop-up for a
 * quiet call, and still show one Android lets ring through (a starred
 * contact, a repeat caller, whatever the user allowed).
 */
internal object CallDnd {
    /**
     * A phone call, by Do Not Disturb's settings, for Android before 13
     * (which has no way to ask about a number): [filter] is the current
     * interruption filter, [categories] and [callSenders] the policy's
     * priority categories and call senders; [contact], [starred] and
     * [repeatCaller] what's known of the caller.
     */
    fun quietByPolicy(
        filter: Int,
        categories: Int,
        callSenders: Int,
        contact: Boolean,
        starred: Boolean,
        repeatCaller: Boolean,
    ): Boolean = when (filter) {
        NotificationManager.INTERRUPTION_FILTER_PRIORITY -> {
            val sender = when (callSenders) {
                NotificationManager.Policy.PRIORITY_SENDERS_ANY -> true
                NotificationManager.Policy.PRIORITY_SENDERS_CONTACTS -> contact || starred
                NotificationManager.Policy.PRIORITY_SENDERS_STARRED -> starred
                else -> false
            }
            val calls = categories and NotificationManager.Policy.PRIORITY_CATEGORY_CALLS != 0 && sender
            val repeat = categories and NotificationManager.Policy.PRIORITY_CATEGORY_REPEAT_CALLERS != 0 && repeatCaller
            !(calls || repeat)
        }
        NotificationManager.INTERRUPTION_FILTER_NONE, NotificationManager.INTERRUPTION_FILTER_ALARMS -> true
        // Off, or a filter Android doesn't name: the call rings.
        else -> false
    }

    /**
     * A call in an app, by its notification: [filter] is the current
     * interruption filter, [matches] its ranking's `matchesInterruptionFilter()`
     * (null when the ranking isn't known). Null when it can't be told.
     */
    fun quietByRanking(filter: Int, matches: Boolean?): Boolean? =
        if (filter == NotificationManager.INTERRUPTION_FILTER_ALL) false else matches?.not()

    /** How long Android counts a second call from the same number as a repeat caller. */
    const val REPEAT_CALLER_MS = 15 * 60 * 1000L
}
