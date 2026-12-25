// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.service.notification.NotificationListenerService.REASON_APP_CANCEL
import android.service.notification.NotificationListenerService.REASON_CANCEL
import android.service.notification.NotificationListenerService.REASON_CANCEL_ALL
import android.service.notification.NotificationListenerService.REASON_LISTENER_CANCEL
import app.nectarlink.core.LiveSegment
import app.nectarlink.core.NotificationLive
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SwipedDownloadsTest {
    private var now = 0L
    private val swiped = SwipedDownloads { now }

    private fun live(
        max: UInt? = 100u,
        indeterminate: Boolean = false,
        segments: List<LiveSegment> = emptyList(),
        chronometer: Boolean = false,
    ) = NotificationLive(
        progress = max?.let { 40u },
        max = max,
        indeterminate = indeterminate,
        chip = null,
        segments = segments,
        points = emptyList(),
        chronometer = chronometer,
        countdown = false,
    )

    @Test
    fun aSwipedDownloadStaysAwayUntilItEnds() {
        for (reason in listOf(REASON_CANCEL, REASON_CANCEL_ALL)) {
            swiped.onRemoved("file", reason) { true }
            assertTrue(swiped.holdsBack("file") { true })
            assertTrue(swiped.holdsBack("file") { true })
            assertFalse("another notification", swiped.holdsBack("other") { true })
            assertFalse("done shows", swiped.holdsBack("file") { false })
            assertFalse("and so does the next one", swiped.holdsBack("file") { true })
        }
    }

    @Test
    fun anythingElseComesBack() {
        // A swiped message, then a new one in the same conversation.
        swiped.onRemoved("chat", REASON_CANCEL) { false }
        assertFalse(swiped.holdsBack("chat") { false })
        // The app took it back itself, or a PC dismissed it (which the PC remembers, with its Undo).
        for (reason in listOf(REASON_APP_CANCEL, REASON_LISTENER_CANCEL)) {
            swiped.onRemoved("file", REASON_CANCEL) { true }
            swiped.onRemoved("file", reason) { true }
            assertFalse(swiped.holdsBack("file") { true })
        }
    }

    @Test
    fun oneThatWentQuietIsForgotten() {
        swiped.onRemoved("file", REASON_CANCEL) { true }
        now += SwipedDownloads.QUIET_MS
        assertTrue(swiped.holdsBack("file") { true })
        now += SwipedDownloads.QUIET_MS + 1
        assertFalse(swiped.holdsBack("file") { true })
    }

    @Test
    fun onlyAPlainProgressBarIsADownload() {
        assertTrue(SwipedDownloads.isDownload(live()))
        assertTrue(SwipedDownloads.isDownload(live(max = null, indeterminate = true)))
        assertFalse(SwipedDownloads.isDownload(null))
        assertFalse(SwipedDownloads.isDownload(live(max = null, chronometer = true)))
        assertFalse(SwipedDownloads.isDownload(live(segments = listOf(LiveSegment(length = 10u, color = null)))))
    }
}
