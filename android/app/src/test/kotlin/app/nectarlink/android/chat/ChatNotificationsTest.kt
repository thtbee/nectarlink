// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.chat

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import androidx.core.app.NotificationCompat
import app.nectarlink.android.notifications.PermissionAsks
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** A note's notification follows the note, and keeps its own place among NectarLink's others. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class ChatNotificationsTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)

    @Before
    fun allowNotifications() {
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    @After
    fun clear() = ChatNotifications.cancelAll(app)

    private fun shown(): Notification = manager.activeNotifications.single().notification

    private fun texts(): List<String> =
        NotificationCompat.MessagingStyle.extractMessagingStyleFromNotification(shown())!!.messages.map { it.text.toString() }

    @Test
    fun `a changed note shows its new text, without a sound`() {
        ChatNotifications.show(app, PC, "Desk", "n1", "at 5")
        ChatNotifications.show(app, PC, "Desk", "n2", "bring the cable")
        ChatNotifications.changed(app, PC, "Desk", "n1", "at 6")
        assertEquals(listOf("at 6", "bring the cable"), texts())
        assertTrue(shown().flags and Notification.FLAG_ONLY_ALERT_ONCE != 0)
        // The next one is heard again.
        ChatNotifications.show(app, PC, "Desk", "n3", "ok?")
        assertEquals(listOf("at 6", "bring the cable", "ok?"), texts())
        assertEquals(0, shown().flags and Notification.FLAG_ONLY_ALERT_ONCE)
    }

    @Test
    fun `a deleted note goes, and the notification with the last one`() {
        ChatNotifications.show(app, PC, "Desk", "n1", "one")
        ChatNotifications.show(app, PC, "Desk", "n2", "two")
        ChatNotifications.changed(app, PC, "Desk", "n2", null)
        assertEquals(listOf("one"), texts())
        ChatNotifications.changed(app, PC, "Desk", "n1", null)
        assertEquals(0, manager.activeNotifications.size)
    }

    @Test
    fun `a change to a note that isn't shown brings nothing up`() {
        ChatNotifications.changed(app, PC, "Desk", "n1", "new")
        assertEquals(0, manager.activeNotifications.size)
        ChatNotifications.show(app, PC, "Desk", "n1", "one")
        ChatNotifications.cancel(app, PC)
        ChatNotifications.changed(app, PC, "Desk", "n1", "new")
        assertEquals(0, manager.activeNotifications.size)
    }

    /** Without a group of their own Android bundles them, and a tap opens neither. */
    @Test
    fun `a note and a request keep their own places`() {
        ChatNotifications.show(app, PC, "Desk", "n1", "one")
        PermissionAsks.show(app, PC, "Desk", "allow:storage")
        val groups = manager.activeNotifications.map { it.notification.group }
        assertEquals(2, groups.size)
        groups.forEach(::assertNotNull)
        assertNotEquals(groups[0], groups[1])
        manager.cancelAll()
    }

    private companion object {
        const val PC = "pc"
    }
}
