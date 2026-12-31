// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.Notification.VISIBILITY_PRIVATE
import android.app.Notification.VISIBILITY_PUBLIC
import android.app.Notification.VISIBILITY_SECRET
import app.nectarlink.core.LockScreen
import org.junit.Assert.assertEquals
import org.junit.Test

class OnLockScreenTest {

    /** `Ranking.VISIBILITY_NO_OVERRIDE`. */
    private val nothing = -1000

    @Test
    fun aMessageIsShownUnlessTheUserHidesSensitiveContent() {
        // Private is what every notification is that doesn't say.
        assertEquals(LockScreen.SHOWN, onLockScreen(VISIBILITY_PRIVATE, nothing, hidesSensitive = false))
        assertEquals(LockScreen.SHOWN, onLockScreen(VISIBILITY_PRIVATE, null, hidesSensitive = false))
        assertEquals(LockScreen.PRIVATE, onLockScreen(VISIBILITY_PRIVATE, nothing, hidesSensitive = true))
        assertEquals(LockScreen.SHOWN, onLockScreen(VISIBILITY_PUBLIC, nothing, hidesSensitive = true))
    }

    @Test
    fun whatTheUserPickedForOneChannelCounts() {
        assertEquals(LockScreen.PRIVATE, onLockScreen(VISIBILITY_PUBLIC, VISIBILITY_PRIVATE, hidesSensitive = false))
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_PUBLIC, VISIBILITY_SECRET, hidesSensitive = false))
    }

    @Test
    fun aSecretOneStaysSecret() {
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_SECRET, nothing, hidesSensitive = false))
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_SECRET, VISIBILITY_PRIVATE, hidesSensitive = false))
    }
}
