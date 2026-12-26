// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotificationRebindTest {
    @Test
    fun theListenerAsksToBeBoundAgainOnlyWhenAllowedAndNotQuit() {
        assertTrue(NotificationListener.shouldRebind(quit = false, allowed = true))
        // After Quit the listener lets go on purpose: asking again would loop.
        assertFalse(NotificationListener.shouldRebind(quit = true, allowed = true))
        assertFalse(NotificationListener.shouldRebind(quit = false, allowed = false))
        assertFalse(NotificationListener.shouldRebind(quit = true, allowed = false))
    }
}
