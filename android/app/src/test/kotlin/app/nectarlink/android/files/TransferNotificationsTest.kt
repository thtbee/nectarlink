// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.files

import app.nectarlink.android.files.TransferNotifications.APK_MIME
import app.nectarlink.android.files.TransferNotifications.PROGRESS_EVERY_MS
import app.nectarlink.android.files.TransferNotifications.PROGRESS_IDLE_EVERY_MS
import app.nectarlink.android.files.TransferNotifications.Posted
import app.nectarlink.android.files.TransferNotifications.Stage
import app.nectarlink.android.files.TransferNotifications.Tap
import app.nectarlink.android.files.TransferNotifications.progressDue
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferNotificationsTest {
    @Test
    fun `the chooser preserves a common MIME type or uses a wildcard for mixed files`() {
        assertEquals("application/pdf", TransferNotifications.shareMimeType(listOf("application/pdf")))
        assertEquals("image/jpeg", TransferNotifications.shareMimeType(listOf("image/jpeg", "image/jpeg")))
        assertEquals("image/*", TransferNotifications.shareMimeType(listOf("image/jpeg", "image/png")))
        assertEquals("*/*", TransferNotifications.shareMimeType(listOf("image/png", "text/plain")))
    }

    @Test
    fun `a file that didn't come doesn't say that the PC takes none`() {
        assertEquals("denied", TransferNotifications.shownReason("denied", incoming = false))
        assertEquals(null, TransferNotifications.shownReason("denied", incoming = true))
        assertEquals("unreachable", TransferNotifications.shownReason("unreachable", incoming = true))
        assertEquals(null, TransferNotifications.shownReason(null, incoming = false))
    }

    @Test
    fun `documents from the PC don't open by themselves unless the user turns it on`() {
        assertFalse(TransferNotifications.OPEN_SHARED_FILES_DEFAULT)
    }

    @Test
    fun `only a single safe document the PC handed off counts`() {
        assertTrue(TransferNotifications.isHandoffDocument(openOnArrival = true, published = 1, sent = 1, safe = true))
        // An ordinary send never opens.
        assertFalse(TransferNotifications.isHandoffDocument(openOnArrival = false, published = 1, sent = 1, safe = true))
        // A type that could run something never opens.
        assertFalse(TransferNotifications.isHandoffDocument(openOnArrival = true, published = 1, sent = 1, safe = false))
        // Nor does anything that came with other files.
        assertFalse(TransferNotifications.isHandoffDocument(openOnArrival = true, published = 2, sent = 2, safe = true))
        assertFalse(TransferNotifications.isHandoffDocument(openOnArrival = true, published = 1, sent = 3, safe = true))
    }

    @Test
    fun `an app from the PC goes to the installer, but never in the Play build`() {
        assertEquals(Tap.INSTALL, TransferNotifications.tapFor(play = false, published = 1, firstMime = APK_MIME, allNamed = true))
        // Play: no installer chooser, alone or with other files; the Downloads list instead.
        assertEquals(Tap.DOWNLOADS, TransferNotifications.tapFor(play = true, published = 1, firstMime = APK_MIME, allNamed = true))
        assertEquals(Tap.DOWNLOADS, TransferNotifications.tapFor(play = true, published = 3, firstMime = APK_MIME, allNamed = true))
    }

    @Test
    fun `other files open the first one, or the Downloads list when a folder came`() {
        for (play in listOf(false, true)) {
            assertEquals(Tap.OPEN_FILE, TransferNotifications.tapFor(play, published = 1, firstMime = "image/jpeg", allNamed = true))
            assertEquals(Tap.DOWNLOADS, TransferNotifications.tapFor(play, published = 4, firstMime = "image/jpeg", allNamed = false))
        }
        // Outside Play, an app that came with other files opens like any other file.
        assertEquals(Tap.OPEN_FILE, TransferNotifications.tapFor(play = false, published = 2, firstMime = APK_MIME, allNamed = true))
    }

    // #1101: progress posts can wake the status bar on some phones, so a
    // running transfer shows its progress about once a second at most.
    @Test
    fun `a new transfer or a new stage shows at once`() {
        assertTrue(progressDue(null, Stage.RUNNING, 0, nowMs = 10))
        val running = Posted(atMs = 1_000, stage = Stage.RUNNING, percent = 40)
        assertTrue(progressDue(running, Stage.PAUSED, 40, nowMs = 1_001))
        assertTrue(progressDue(Posted(1_000, Stage.PAUSED, 40), Stage.RUNNING, 40, nowMs = 1_001))
        assertTrue(progressDue(Posted(1_000, Stage.WAITING, 0), Stage.RUNNING, 0, nowMs = 1_001))
    }

    @Test
    fun `running progress shows at most once a second`() {
        val last = Posted(atMs = 1_000, stage = Stage.RUNNING, percent = 40)
        assertFalse(progressDue(last, Stage.RUNNING, 41, nowMs = 1_250))
        assertFalse(progressDue(last.copy(stage = Stage.PREPARING), Stage.PREPARING, 41, nowMs = 1_250))
        assertFalse(progressDue(last, Stage.RUNNING, 55, nowMs = 1_000 + PROGRESS_EVERY_MS - 1))
        assertTrue(progressDue(last, Stage.RUNNING, 41, nowMs = 1_000 + PROGRESS_EVERY_MS))
    }

    @Test
    fun `the same percent shows again only after a few seconds`() {
        val last = Posted(atMs = 1_000, stage = Stage.RUNNING, percent = 40)
        assertFalse(progressDue(last, Stage.RUNNING, 40, nowMs = 1_000 + PROGRESS_EVERY_MS))
        assertFalse(progressDue(last, Stage.RUNNING, 40, nowMs = 1_000 + PROGRESS_IDLE_EVERY_MS - 1))
        assertTrue(progressDue(last, Stage.RUNNING, 40, nowMs = 1_000 + PROGRESS_IDLE_EVERY_MS))
    }

    @Test
    fun `waiting or paused shows again only when it changed`() {
        val paused = Posted(atMs = 1_000, stage = Stage.PAUSED, percent = 40)
        assertFalse(progressDue(paused, Stage.PAUSED, 40, nowMs = 60_000))
        assertTrue(progressDue(paused, Stage.PAUSED, 41, nowMs = 1_001))
        val waiting = Posted(atMs = 1_000, stage = Stage.WAITING, percent = 0)
        assertFalse(progressDue(waiting, Stage.WAITING, 0, nowMs = 60_000))
    }
}
