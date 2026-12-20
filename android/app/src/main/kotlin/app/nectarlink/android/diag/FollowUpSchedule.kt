// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

/**
 * When the Google Play and F-Droid builds run [Reports.followUp] in the
 * background: the daily count, reports waiting to go and replies to them. The
 * GitHub build runs it with its update check; the store builds have none, so
 * their stand-in for the updater runs it on this schedule instead.
 */
internal object FollowUpSchedule {
    /** As often as the GitHub build's Nightly checks: the daily count itself goes once a day. */
    const val EVERY_MS = 6L * 3600 * 1000

    /** A UTC day boundary alone never makes the first count due. */
    fun firstCountDue(enabledAt: Long, now: Long): Boolean =
        enabledAt > 0 && now - enabledAt >= 24L * 3600 * 1000

    /** Whether it's due at [now], having last run at [last] (0: never). A clock set back counts as due. */
    fun due(last: Long, now: Long): Boolean = now - last !in 0 until EVERY_MS
}
