// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

import app.nectarlink.android.files.TransferNotifications.APK_MIME
import app.nectarlink.android.files.TransferNotifications.Tap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TransferNotificationsTest {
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
}
