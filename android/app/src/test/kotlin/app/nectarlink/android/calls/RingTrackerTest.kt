// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RingTrackerTest {
    @Test
    fun `a ringtone that stops while the call rings is a silenced ring, once`() {
        val ring = RingTracker()
        assertFalse(ring.look(ringtonePlaying = true, callRinging = true))
        assertFalse(ring.look(ringtonePlaying = true, callRinging = true))
        assertTrue(ring.look(ringtonePlaying = false, callRinging = true))
        // Nothing more to tell until it plays again.
        assertFalse(ring.look(ringtonePlaying = false, callRinging = true))
    }

    @Test
    fun `a phone on vibrate plays no ringtone, so nothing stops`() {
        val ring = RingTracker()
        repeat(3) { assertFalse(ring.look(ringtonePlaying = false, callRinging = true)) }
    }

    @Test
    fun `a ringtone that stops with the call is not a silenced ring`() {
        val ring = RingTracker()
        ring.look(ringtonePlaying = true, callRinging = true)
        assertFalse(ring.look(ringtonePlaying = false, callRinging = false))
        // And the next call starts afresh.
        assertFalse(ring.look(ringtonePlaying = false, callRinging = true))
    }

    @Test
    fun `a reset forgets the ringtone heard for the call before`() {
        val ring = RingTracker()
        ring.look(ringtonePlaying = true, callRinging = true)
        ring.reset()
        assertFalse(ring.look(ringtonePlaying = false, callRinging = true))
    }
}
