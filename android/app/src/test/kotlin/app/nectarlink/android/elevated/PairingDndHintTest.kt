// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import android.app.NotificationManager
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The Do Not Disturb hint shows for the user's own request only (#899). */
class PairingDndHintTest {
    private val holdsBack = listOf(
        NotificationManager.INTERRUPTION_FILTER_PRIORITY,
        NotificationManager.INTERRUPTION_FILTER_ALARMS,
        NotificationManager.INTERRUPTION_FILTER_NONE,
    )

    @Test
    fun `asking for the code under Do Not Disturb explains it`() {
        for (filter in holdsBack) assertTrue("filter $filter", PairingNotification.showsDndHint(true, filter))
    }

    @Test
    fun `pairing updates never explain it again`() {
        for (filter in holdsBack) assertFalse("filter $filter", PairingNotification.showsDndHint(false, filter))
    }

    @Test
    fun `nothing to explain when every notification comes through`() {
        assertFalse(PairingNotification.showsDndHint(true, NotificationManager.INTERRUPTION_FILTER_ALL))
        assertFalse(PairingNotification.showsDndHint(true, NotificationManager.INTERRUPTION_FILTER_UNKNOWN))
    }
}
