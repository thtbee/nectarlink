// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

import app.nectarlink.android.core.Core.PadAccess
import app.nectarlink.core.Link
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Whether the Gamepad's controller is in the PC, and what the screen says when it isn't. */
class PadConnectionTest {
    @Test
    fun `over Bluetooth alone it says so instead of looking ready`() {
        val wifi = Link.Online(relayed = false, usb = false, rttMs = 5u)
        assertNull(padBlockedBy(wifi))
        assertEquals(PadAccess.OnlyBluetooth, padBlockedBy(wifi.copy(bluetooth = true)))
        assertEquals(PadAccess.Offline, padBlockedBy(Link.Offline(null)))
    }
}
