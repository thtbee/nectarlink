// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.files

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
}
