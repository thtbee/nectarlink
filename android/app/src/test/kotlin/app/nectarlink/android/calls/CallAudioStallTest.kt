// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.calls

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CallAudioStallTest {
    @Test
    fun aPcHeardRecentlyIsFine() {
        assertFalse(CallAudioStall.stalled(now = 20_000, startedAt = 1_000, heardAt = 19_000))
        assertFalse(CallAudioStall.stalled(now = 22_000, startedAt = 1_000, heardAt = 19_000))
    }

    @Test
    fun aMicrophoneThatWentQuietEndsItAfterTheLimit() {
        assertTrue(CallAudioStall.stalled(now = 22_001, startedAt = 1_000, heardAt = 19_000))
    }

    @Test
    fun aPcStillStartingItsMicrophoneGetsTime() {
        assertFalse(CallAudioStall.stalled(now = 6_000, startedAt = 1_000, heardAt = 0))
        assertFalse(CallAudioStall.stalled(now = 11_000, startedAt = 1_000, heardAt = 0))
        assertTrue(CallAudioStall.stalled(now = 11_001, startedAt = 1_000, heardAt = 0))
    }
}
