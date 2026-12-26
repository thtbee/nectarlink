// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.app.Notification
import android.app.PendingIntent
import android.os.Bundle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotificationDeepLinkTest {
    private val chat = "com.example.chat"

    private fun target(
        packageName: String = chat,
        creatorPackage: String? = chat,
        isActivity: Boolean = true,
        flags: Int = 0,
        send: (Bundle?) -> Unit = {},
    ) = NotificationDeepLink.Target(packageName, creatorPackage, isActivity, flags, send)

    private fun open(
        found: NotificationDeepLink.Target?,
        displayId: Int = 7,
        key: String = "0|com.example.chat|42|null|10123",
        dismiss: (String) -> Unit = {},
        buildOptions: (Int) -> Bundle? = { null },
    ) = NotificationDeepLink.openWith(chat, key, displayId, { found }, dismiss, buildOptions)

    @Test
    fun sendsTheIntentWithTheWindowsDisplay() {
        var display = -1
        var sent = false
        assertTrue(open(target(send = { sent = true }), buildOptions = { display = it; null }))
        assertEquals(7, display)
        assertTrue(sent)
    }

    @Test
    fun neverOnThePhonesOwnScreen() {
        var looked = false
        val lookup: (String) -> NotificationDeepLink.Target? = { looked = true; target() }
        assertFalse(NotificationDeepLink.openWith(chat, "k", 0, lookup) { null })
        assertFalse(NotificationDeepLink.openWith(chat, "k", -1, lookup) { null })
        assertFalse(NotificationDeepLink.openWith(chat, "", 7, lookup) { null })
        assertFalse(looked)
    }

    @Test
    fun clearsAnAutoCancelNotificationOnceOpened() {
        val calls = mutableListOf<String>()
        assertTrue(
            open(
                target(flags = Notification.FLAG_AUTO_CANCEL, send = { calls.add("sent") }),
                key = "k",
                dismiss = { calls.add("cleared $it") },
            ),
        )
        assertEquals(listOf("sent", "cleared k"), calls)
    }

    @Test
    fun keepsANotificationATapWouldKeep() {
        var cleared = false
        assertTrue(open(target(flags = Notification.FLAG_ONGOING_EVENT), dismiss = { cleared = true }))
        assertFalse(cleared)
    }

    @Test
    fun aClearThatFailsStillOpened() {
        assertTrue(
            open(target(flags = Notification.FLAG_AUTO_CANCEL), dismiss = { throw SecurityException("listener gone") }),
        )
    }

    @Test
    fun nothingWhenTheNotificationIsGone() {
        assertFalse(open(null))
    }

    @Test
    fun onlyTheWindowsOwnAppsActivity() {
        var sent = false
        val send: (Bundle?) -> Unit = { sent = true }
        assertFalse("another app's notification", open(target(packageName = "com.other.app", send = send)))
        assertFalse("an intent another app made", open(target(creatorPackage = "com.other.app", send = send)))
        assertFalse("no maker known", open(target(creatorPackage = null, send = send)))
        assertFalse("a broadcast or service", open(target(isActivity = false, send = send)))
        assertFalse(sent)
    }

    @Test
    fun staysAsItIsWhenAndroidRefuses() {
        var cleared = false
        for (refusal in listOf(
            PendingIntent.CanceledException("cancelled"),
            SecurityException("not allowed on that display"),
            IllegalStateException("background start refused"),
        )) {
            val opened = open(
                target(flags = Notification.FLAG_AUTO_CANCEL, send = { throw refusal }),
                dismiss = { cleared = true },
            )
            assertFalse("${refusal::class.simpleName}", opened)
        }
        assertFalse("the notification stays when it didn't open", cleared)
    }
}
