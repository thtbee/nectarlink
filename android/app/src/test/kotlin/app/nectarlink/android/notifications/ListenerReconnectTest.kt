// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import app.nectarlink.android.notifications.ListenerReconnect.Step
import org.junit.Assert.assertEquals
import org.junit.Test

/** Connecting a listener Android holds as granted but never connected (#1625). */
class ListenerReconnectTest {
    private fun next(
        granted: Boolean = true,
        connected: Boolean = false,
        quit: Boolean = false,
        elevated: Boolean = true,
        sdk: Int = 36,
        asked: Boolean = false,
        turned: Boolean = false,
    ) = ListenerReconnect.next(granted, connected, quit, elevated, sdk, asked, turned)

    @Test
    fun grantedButNotConnectedAsksAndroidFirst() {
        assertEquals(Step.ASK_ANDROID, next())
        assertEquals(Step.ASK_ANDROID, next(elevated = false))
    }

    @Test
    fun stillNotConnectedAfterAskingTurnsAccessOffAndOnThroughElevated() {
        assertEquals(Step.TURN_OFF_AND_ON, next(asked = true))
        assertEquals(Step.TURN_OFF_AND_ON, next(asked = true, sdk = 29))
    }

    @Test
    fun withoutElevatedOrBeforeAndroid10ThereIsNothingMore() {
        assertEquals(Step.NOTHING, next(asked = true, elevated = false))
        // `cmd notification` takes the user from Android 10.
        assertEquals(Step.NOTHING, next(asked = true, sdk = 28))
    }

    @Test
    fun neverTwice() {
        assertEquals(Step.NOTHING, next(asked = true, turned = true))
    }

    @Test
    fun nothingOnceConnected() {
        assertEquals(Step.NOTHING, next(connected = true))
        assertEquals(Step.NOTHING, next(connected = true, asked = true))
    }

    @Test
    fun nothingAfterQuit() {
        // The listener lets go on purpose after Quit.
        assertEquals(Step.NOTHING, next(quit = true))
        assertEquals(Step.NOTHING, next(quit = true, asked = true))
    }

    @Test
    fun nothingWithoutAccess() {
        // Access is the user's to give: never turned on for them.
        assertEquals(Step.NOTHING, next(granted = false))
        assertEquals(Step.NOTHING, next(granted = false, asked = true))
    }
}
