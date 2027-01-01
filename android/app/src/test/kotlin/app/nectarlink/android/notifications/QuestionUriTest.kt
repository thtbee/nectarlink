// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Intent
import app.nectarlink.android.R
import app.nectarlink.android.chat.ChatNotifications
import app.nectarlink.android.clipboard.ClipboardNotifications
import app.nectarlink.android.clipboard.SendActivity
import app.nectarlink.android.diag.LogRequests
import app.nectarlink.android.elevated.DeviceControlRequest
import app.nectarlink.android.media.WatchOffers
import app.nectarlink.android.mic.MicRequests
import app.nectarlink.android.ui.MainActivity
import app.nectarlink.android.widget.Widgets
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** What a notification's buttons do stays as it was posted, whatever another device or another kind posts after it. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class QuestionUriTest {
    private val app = RuntimeEnvironment.getApplication()
    private val manager = app.getSystemService(NotificationManager::class.java)

    @Before
    fun allowNotifications() {
        assertEquals("two IDs with one hash", FIRST.hashCode(), SECOND.hashCode())
        shadowOf(app).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun intents(notification: Notification): List<PendingIntent> =
        (listOf(notification.contentIntent, notification.deleteIntent) + notification.actions.orEmpty().map { it.actionIntent })
            .filterNotNull()

    @Suppress("DEPRECATION")
    private fun says(intent: PendingIntent): Map<String, Any?> =
        shadowOf(intent).savedIntent.extras?.let { extras -> extras.keySet().associateWith { extras.get(it) } }.orEmpty()

    /** Posts for one device, then for the other: the first one's intents still say the same. */
    private fun staysItsOwn(what: String, post: (String) -> Unit) {
        manager.cancelAll()
        post(FIRST)
        val first = intents(manager.activeNotifications.single().notification)
        val before = first.map(::says)
        assertTrue(what, before.any { it.isNotEmpty() })
        post(SECOND)
        assertEquals(what, before, first.map(::says))
    }

    @Test
    fun `each device's buttons stay its own`() {
        staysItsOwn("control") { DeviceControlRequest.show(app, it, "Phone") }
        staysItsOwn("log") { LogRequests.show(app, it, "PC") }
        staysItsOwn("microphone") { MicRequests.show(app, it, "PC") }
        staysItsOwn("chat") { ChatNotifications.show(app, it, "PC", "n1", "from $it") }
        staysItsOwn("watch") { WatchOffers.show(app, it, "PC", "player", "Film") }
        staysItsOwn("copied picture") { ClipboardNotifications.showSavePrompt(app, "PC", it, "image/png") }
        val poster = PcNotificationPoster(app)
        staysItsOwn("cleared") {
            poster.post(
                it,
                MirroredNotification(
                    key = "k", app = "app", appName = "App", title = "Title", text = "Text", sub = null, `when` = 0L,
                    actions = emptyList(), silent = true, icon = null, image = null, live = null,
                ),
            )
        }
    }

    @Test
    fun `two devices that ask to control this one both show`() {
        manager.cancelAll()
        DeviceControlRequest.show(app, FIRST, "Phone")
        DeviceControlRequest.show(app, SECOND, "Tablet")
        assertEquals(2, manager.activeNotifications.size)
        DeviceControlRequest.dismiss(app, FIRST)
        assertEquals(
            app.getString(R.string.device_control_request_title, "Tablet"),
            manager.activeNotifications.single().notification.extras.getString(Notification.EXTRA_TITLE),
        )
    }

    /** PCs' battery notices and others only open NectarLink, with the same request code. */
    @Test
    fun `another notification of a PC doesn't change its chat's`() {
        manager.cancelAll()
        ChatNotifications.show(app, FIRST, "PC", "n1", "Hello")
        val chat = manager.activeNotifications.single().notification.contentIntent
        PendingIntent.getActivity(
            app, FIRST.hashCode(), Intent(app, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        assertEquals(FIRST, says(chat)[ChatNotifications.EXTRA_OPEN_CHAT])
    }

    @Test
    fun `two widgets send to their own PCs`() {
        val sends = listOf<(String) -> Intent>({ SendActivity.sendClipboardIntent(app, it) }, { SendActivity.sendFilesIntent(app, it) })
        for (send in sends) {
            val desk = Widgets.send(app, 1, send("desk"), "desk")
            val laptop = Widgets.send(app, 1, send("laptop"), "laptop")
            assertEquals("desk", says(desk)[SendActivity.EXTRA_PC_ID])
            assertEquals("laptop", says(laptop)[SendActivity.EXTRA_PC_ID])
        }
    }

    private companion object {
        const val FIRST = "Aa"
        const val SECOND = "BB"
    }
}
