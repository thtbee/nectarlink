// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.Application
import android.app.KeyguardManager
import android.app.Notification.VISIBILITY_PRIVATE
import android.app.Notification.VISIBILITY_PUBLIC
import android.app.Notification.VISIBILITY_SECRET
import android.content.Context
import android.provider.Settings
import app.nectarlink.core.LockScreen
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class OnLockScreenTest {
    private val context: Context = RuntimeEnvironment.getApplication()

    /** `Ranking.VISIBILITY_NO_OVERRIDE`. */
    private val nothing = -1000

    @Test
    fun aMessageIsShownUnlessTheUserHidesSensitiveContent() {
        // Private is what every notification is that doesn't say.
        assertEquals(LockScreen.SHOWN, onLockScreen(VISIBILITY_PRIVATE, nothing, hidesSensitive = false, showsNone = false))
        assertEquals(LockScreen.PRIVATE, onLockScreen(VISIBILITY_PRIVATE, nothing, hidesSensitive = true, showsNone = false))
        assertEquals(LockScreen.SHOWN, onLockScreen(VISIBILITY_PUBLIC, nothing, hidesSensitive = true, showsNone = false))
    }

    @Test
    fun whatTheUserPickedForOneChannelCounts() {
        assertEquals(LockScreen.PRIVATE, onLockScreen(VISIBILITY_PUBLIC, VISIBILITY_PRIVATE, hidesSensitive = false, showsNone = false))
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_PUBLIC, VISIBILITY_SECRET, hidesSensitive = false, showsNone = false))
    }

    @Test
    fun aSecretOneStaysSecret() {
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_SECRET, nothing, hidesSensitive = false, showsNone = false))
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_SECRET, VISIBILITY_PRIVATE, hidesSensitive = false, showsNone = false))
    }

    @Test
    fun aLockScreenWithoutNotificationsShowsNone() {
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_PUBLIC, nothing, hidesSensitive = false, showsNone = true))
        assertEquals(LockScreen.SECRET, onLockScreen(VISIBILITY_PRIVATE, VISIBILITY_PRIVATE, hidesSensitive = true, showsNone = true))

        assertFalse("Android shows them unless the user says otherwise", lockScreenShowsNone(context))
        Settings.Secure.putInt(context.contentResolver, "lock_screen_show_notifications", 0)
        assertTrue(lockScreenShowsNone(context))
        Settings.Secure.putInt(context.contentResolver, "lock_screen_show_notifications", 1)
        assertFalse(lockScreenShowsNone(context))
    }

    @Test
    fun withoutAndroidsAnswerForAChannelOnlyTheAppShows() {
        assertEquals(LockScreen.PRIVATE, onLockScreen(VISIBILITY_PUBLIC, null, hidesSensitive = false, showsNone = false))
    }

    @Test
    fun sensitiveContentNeedsAYesOnAPhoneWithAScreenLock() {
        val keyguard = shadowOf(context.getSystemService(KeyguardManager::class.java))
        keyguard.setIsDeviceSecure(false)
        assertFalse("nothing is locked away", lockScreenHidesSensitive(context))
        keyguard.setIsDeviceSecure(true)
        assertTrue(lockScreenHidesSensitive(context))
        Settings.Secure.putInt(context.contentResolver, "lock_screen_allow_private_notifications", 1)
        assertFalse(lockScreenHidesSensitive(context))
        Settings.Secure.putInt(context.contentResolver, "lock_screen_allow_private_notifications", 0)
        assertTrue(lockScreenHidesSensitive(context))
    }
}
