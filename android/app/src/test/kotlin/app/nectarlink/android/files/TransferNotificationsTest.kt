// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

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
}
