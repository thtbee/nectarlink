// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.toggles

import android.service.notification.NotificationListenerService
import app.nectarlink.android.notifications.NotificationListener
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PcActivePolicyTest {
    @Test
    fun pcActiveCapabilitiesAdvertiseWantOnlyWhenQuietIsEnabled() {
        assertEquals(
            listOf(PhoneToggles.CAP_PC_ACTIVE_OPT_IN),
            PhoneToggles.pcActiveCapabilities(quietWhileUsingPc = false),
        )
        assertEquals(
            listOf(PhoneToggles.CAP_PC_ACTIVE_OPT_IN, PhoneToggles.CAP_PC_ACTIVE_WANT),
            PhoneToggles.pcActiveCapabilities(quietWhileUsingPc = true),
        )
    }

    @Test
    fun hostHintSkipsRedundantBinderCallsWhenUnchanged() {
        val quietHint = NotificationListener.desiredHostHint(quiet = true)
        val normalHint = NotificationListener.desiredHostHint(quiet = false)
        assertEquals(NotificationListenerService.HINT_HOST_DISABLE_NOTIFICATION_EFFECTS, quietHint)
        assertEquals(0, normalHint)

        assertTrue(NotificationListener.shouldApplyHostHint(normalHint, lastApplied = null))
        assertFalse(NotificationListener.shouldApplyHostHint(normalHint, lastApplied = normalHint))
        assertTrue(NotificationListener.shouldApplyHostHint(quietHint, lastApplied = normalHint))
        assertFalse(NotificationListener.shouldApplyHostHint(quietHint, lastApplied = quietHint))
        assertTrue(NotificationListener.shouldApplyHostHint(normalHint, lastApplied = quietHint))
    }

    @Test
    fun pcActiveFlagPersistsUntilClearedExplicitly() {
        NotificationListener.setPcActive(false)
        assertFalse(NotificationListener.isPcActive())
        NotificationListener.setPcActive(true)
        assertTrue(NotificationListener.isPcActive())
        NotificationListener.setPcActive(false)
        assertFalse(NotificationListener.isPcActive())
    }
}
