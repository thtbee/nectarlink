// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import org.junit.Assert.assertEquals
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
class PcNotificationPosterTest {
    @Test
    fun `a PC's notification never takes the place of one of the app's own`() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = app.getSystemService(NotificationManager::class.java)
        val poster = PcNotificationPoster(app)
        val mirrored = MirroredNotification(
            key = "k", app = "app", appName = "App", title = "Title", text = "Text", sub = null, `when` = 0L,
            actions = emptyList(), silent = true, icon = null, image = null, live = null,
        )
        // The app's own has the number the PC's key comes to.
        val id = "pc:k".hashCode()
        val own = Notification.Builder(app, PcNotificationPoster.CHANNEL_ID).setContentTitle("In use").build()
        manager.notify(id, own)
        poster.post("pc", mirrored)
        assertEquals(2, shadowOf(manager).size())
        assertEquals("In use", shadowOf(manager).getNotification(id).extras.getString(Notification.EXTRA_TITLE))

        poster.cancel("pc", "k")
        assertEquals(1, shadowOf(manager).size())
    }

    @Test
    fun `what a device cleared goes after the app restarted, and all of it once it's removed`() {
        val app = RuntimeEnvironment.getApplication()
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        val manager = app.getSystemService(NotificationManager::class.java)
        fun mirrored(key: String) = MirroredNotification(
            key = key, app = "app", appName = "App", title = key, text = "Text", sub = null, `when` = 0L,
            actions = emptyList(), silent = true, icon = null, image = null, live = null,
        )
        fun shown() = manager.activeNotifications.map { it.tag + " " + it.notification.extras.getString(Notification.EXTRA_TITLE) }.toSet()
        PcNotificationPoster(app).apply {
            post("pc", mirrored("read"))
            post("pc", mirrored("unread"))
            post("other", mirrored("read"))
        }
        // Another process: it knows none of them.
        val restarted = PcNotificationPoster(app)
        restarted.reset("pc", listOf(mirrored("unread")))
        assertEquals(setOf("device:pc unread", "device:other read"), shown())

        PcNotificationPoster(app).cancelAll("pc")
        assertEquals(setOf("device:other read"), shown())
    }

    @Test
    fun `notification icons are decoded at a bounded size`() {
        assertEquals(1, PcNotificationPoster.iconSampleSize(64, 64))
        assertEquals(2, PcNotificationPoster.iconSampleSize(512, 512))
        assertEquals(32, PcNotificationPoster.iconSampleSize(10000, 10000))
        val sample = PcNotificationPoster.iconSampleSize(30000, 20000)
        assertTrue(sample and (sample - 1) == 0)
        assertTrue(maxOf(30000, 20000) / sample <= 512)
    }
}
