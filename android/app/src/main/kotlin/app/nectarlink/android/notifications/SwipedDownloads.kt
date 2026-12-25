// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.os.SystemClock
import android.service.notification.NotificationListenerService
import app.nectarlink.core.NotificationLive

/**
 * Downloads the user swiped away on this phone while they ran (#1723). The app
 * posts its next step a moment later, which would pop up on PCs as a new
 * notification each time, so those stay on the phone until the download ends.
 *
 * Only the listener's worker uses it.
 */
internal class SwipedDownloads(private val nowMs: () -> Long = SystemClock::elapsedRealtime) {
    /** When each was last heard of, by key. */
    private val swiped = HashMap<String, Long>()

    /** A notification went away; [download] says whether it showed one under way. */
    fun onRemoved(key: String, reason: Int, download: () -> Boolean) {
        if (reason in BY_THE_USER && download()) swiped[key] = nowMs() else swiped.remove(key)
    }

    /** Whether this post is a step of a download swiped away. Its end isn't, nor is one after [QUIET_MS] without any. */
    fun holdsBack(key: String, download: () -> Boolean): Boolean {
        val last = swiped[key] ?: return false
        val now = nowMs()
        if (now - last > QUIET_MS || !download()) {
            swiped.remove(key)
            return false
        }
        swiped[key] = now
        return true
    }

    fun clear() = swiped.clear()

    companion object {
        /** An app that takes its notification back between two steps can't be heard: another download by then. */
        const val QUIET_MS = 5 * 60_000L

        private val BY_THE_USER = setOf(
            NotificationListenerService.REASON_CANCEL,
            NotificationListenerService.REASON_CANCEL_ALL,
            NotificationListenerService.REASON_GROUP_SUMMARY_CANCELED,
        )

        /**
         * Whether [live] is a download (an upload, an export) under way: a plain progress
         * bar. One with stages or stops is a ride or a delivery, whose steps are news.
         */
        fun isDownload(live: NotificationLive?): Boolean = live != null &&
            (live.indeterminate || (live.max ?: 0u) > 0u) && live.segments.isEmpty() && live.points.isEmpty()
    }
}
