// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.diag

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FollowUpScheduleTest {
    private val hour = 3600L * 1000

    @Test
    fun the_store_builds_follow_up_every_six_hours() {
        val now = 1_000_000L * hour
        assertTrue("never ran", FollowUpSchedule.due(0, now))
        assertFalse(FollowUpSchedule.due(now - hour, now))
        assertFalse(FollowUpSchedule.due(now - 6 * hour + 1, now))
        assertTrue(FollowUpSchedule.due(now - 6 * hour, now))
        assertTrue("a clock set back doesn't stop it", FollowUpSchedule.due(now + hour, now))
    }
}
