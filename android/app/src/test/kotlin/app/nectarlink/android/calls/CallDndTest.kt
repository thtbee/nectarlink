// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.app.NotificationManager.INTERRUPTION_FILTER_ALARMS
import android.app.NotificationManager.INTERRUPTION_FILTER_ALL
import android.app.NotificationManager.INTERRUPTION_FILTER_NONE
import android.app.NotificationManager.INTERRUPTION_FILTER_PRIORITY
import android.app.NotificationManager.INTERRUPTION_FILTER_UNKNOWN
import android.app.NotificationManager.Policy.PRIORITY_CATEGORY_CALLS
import android.app.NotificationManager.Policy.PRIORITY_CATEGORY_MESSAGES
import android.app.NotificationManager.Policy.PRIORITY_CATEGORY_REPEAT_CALLERS
import android.app.NotificationManager.Policy.PRIORITY_SENDERS_ANY
import android.app.NotificationManager.Policy.PRIORITY_SENDERS_CONTACTS
import android.app.NotificationManager.Policy.PRIORITY_SENDERS_STARRED
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CallDndTest {
    private fun quiet(
        filter: Int = INTERRUPTION_FILTER_PRIORITY,
        categories: Int = PRIORITY_CATEGORY_CALLS,
        senders: Int = PRIORITY_SENDERS_STARRED,
        contact: Boolean = false,
        starred: Boolean = false,
        repeat: Boolean = false,
    ) = CallDnd.quietByPolicy(filter, categories, senders, contact, starred, repeat)

    @Test
    fun with_do_not_disturb_off_every_call_rings() {
        assertFalse(quiet(filter = INTERRUPTION_FILTER_ALL, categories = 0))
        assertFalse(quiet(filter = INTERRUPTION_FILTER_UNKNOWN, categories = 0))
    }

    @Test
    fun total_silence_and_alarms_only_keep_every_call_quiet() {
        for (filter in listOf(INTERRUPTION_FILTER_NONE, INTERRUPTION_FILTER_ALARMS)) {
            assertTrue(quiet(filter = filter, senders = PRIORITY_SENDERS_ANY, starred = true, repeat = true))
        }
    }

    @Test
    fun priority_only_lets_through_the_callers_the_user_allowed() {
        assertTrue("a contact, when only starred ones ring", quiet(contact = true))
        assertFalse(quiet(contact = true, starred = true))
        assertFalse(quiet(senders = PRIORITY_SENDERS_CONTACTS, contact = true))
        assertTrue(quiet(senders = PRIORITY_SENDERS_CONTACTS))
        assertFalse(quiet(senders = PRIORITY_SENDERS_ANY))
        assertTrue("calls not allowed", quiet(categories = PRIORITY_CATEGORY_MESSAGES, senders = PRIORITY_SENDERS_ANY))
    }

    @Test
    fun a_repeat_caller_rings_when_repeat_callers_are_allowed() {
        assertTrue(quiet(categories = 0, repeat = true))
        assertFalse(quiet(categories = PRIORITY_CATEGORY_REPEAT_CALLERS, repeat = true))
        assertTrue(quiet(categories = PRIORITY_CATEGORY_REPEAT_CALLERS))
    }

    @Test
    fun an_app_call_follows_its_notifications_ranking() {
        assertEquals(false, CallDnd.quietByRanking(INTERRUPTION_FILTER_ALL, null))
        assertEquals(false, CallDnd.quietByRanking(INTERRUPTION_FILTER_ALL, false))
        assertEquals(true, CallDnd.quietByRanking(INTERRUPTION_FILTER_PRIORITY, false))
        assertEquals(false, CallDnd.quietByRanking(INTERRUPTION_FILTER_PRIORITY, true))
        assertNull(CallDnd.quietByRanking(INTERRUPTION_FILTER_PRIORITY, null))
    }
}
