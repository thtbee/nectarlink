// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.diag

/**
 * When [Reports.followUp] runs in the background: the daily count, reports
 * waiting to go and replies to them. The updater of each build (the store
 * builds' stand-in for it too) runs it, whether or not it checks for updates.
 */
internal object FollowUpSchedule {
    /** Replies come within hours; the daily count itself goes once a day. */
    const val EVERY_MS = 6L * 3600 * 1000

    /** A UTC day boundary alone never makes the first count due. */
    fun firstCountDue(enabledAt: Long, now: Long): Boolean =
        enabledAt > 0 && now - enabledAt >= 24L * 3600 * 1000

    /** Whether it's due at [now], having last run at [last] (0: never). A clock set back counts as due. */
    fun due(last: Long, now: Long): Boolean = now - last !in 0 until EVERY_MS
}
