// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.elevated

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CallAudioModeTest {
    @Test
    fun startsOnlyInAPhoneCall() {
        assertTrue(CallAudio.callStarted(2)) // MODE_IN_CALL
        assertTrue(CallAudio.callStarted(5)) // MODE_CALL_REDIRECT
        assertFalse(CallAudio.callStarted(0)) // MODE_NORMAL
        assertFalse(CallAudio.callStarted(1)) // MODE_RINGTONE
        assertFalse(CallAudio.callStarted(3)) // MODE_IN_COMMUNICATION, a VoIP app
    }

    @Test
    fun keepsGoingWhenThePhoneMovesTheModeOnRedirect() {
        // #663: the stream stopped a second in, once the mode wasn't exactly MODE_IN_CALL.
        for (mode in 2..6) assertTrue("mode $mode", CallAudio.callGoing(mode))
    }

    @Test
    fun endsWhenTheCallDoes() {
        assertFalse(CallAudio.callGoing(0)) // MODE_NORMAL
        assertFalse(CallAudio.callGoing(1)) // MODE_RINGTONE
        assertFalse(CallAudio.callGoing(-2)) // MODE_INVALID
    }
}
