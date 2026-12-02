// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import android.app.Notification
import android.app.PendingIntent
import android.os.Bundle
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NotificationDeepLinkTest {
    @Test
    fun firesMatchingActivityTargetWithDisplayOptions() {
        var sentDisplay = -1
        var sentBundle: Bundle? = null
        val ok = NotificationDeepLink.openWith(
            pkg = "com.example.chat",
            key = "0|com.example.chat|42|null|1000",
            displayId = 7,
            lookup = {
                NotificationDeepLink.Target(
                    packageName = "com.example.chat",
                    isActivity = true,
                    send = { opts -> sentBundle = opts },
                )
            },
            buildOptions = { id ->
                sentDisplay = id
                null
            },
        )
        assertTrue(ok)
        assertEquals(7, sentDisplay)
        assertEquals(null, sentBundle)
    }

    @Test
    fun dismissesAutoCancelNotificationAfterSendingItsIntent() {
        val calls = mutableListOf<String>()
        assertTrue(NotificationDeepLink.openWith(
            pkg = "com.example.chat",
            key = "k",
            displayId = 4,
            lookup = {
                NotificationDeepLink.Target("com.example.chat", true, Notification.FLAG_AUTO_CANCEL) {
                    calls.add("sent")
                }
            },
            dismiss = { calls.add("dismissed $it") },
            buildOptions = { null },
        ))
        assertEquals(listOf("sent", "dismissed k"), calls)
    }

    @Test
    fun keepsNotificationWithoutAutoCancelAfterSendingItsIntent() {
        var dismissed = false
        assertTrue(NotificationDeepLink.openWith(
            pkg = "com.example.chat",
            key = "k",
            displayId = 4,
            lookup = { NotificationDeepLink.Target("com.example.chat", true, Notification.FLAG_ONGOING_EVENT) {} },
            dismiss = { dismissed = true },
            buildOptions = { null },
        ))
        assertFalse(dismissed)
    }

    @Test
    fun skipsInvalidDisplayOrEmptyKeyOrMissingNotification() {
        var called = false
        val lookup: (String) -> NotificationDeepLink.Target? = {
            called = true
            null
        }
        assertFalse(NotificationDeepLink.openWith("com.example.chat", "k", -1, lookup) { null })
        assertFalse(NotificationDeepLink.openWith("com.example.chat", "", 3, lookup) { null })
        assertFalse(called)
        assertFalse(NotificationDeepLink.openWith("com.example.chat", "k", 3, lookup) { null })
        assertTrue(called)
    }

    @Test
    fun skipsMismatchedPackageOrNonActivityPendingIntent() {
        var sent = false
        val wrongPkg = NotificationDeepLink.openWith(
            pkg = "com.example.chat",
            key = "k",
            displayId = 4,
            lookup = {
                NotificationDeepLink.Target("com.other.app", isActivity = true) { sent = true }
            },
            buildOptions = { null },
        )
        val nonActivity = NotificationDeepLink.openWith(
            pkg = "com.example.chat",
            key = "k",
            displayId = 4,
            lookup = {
                NotificationDeepLink.Target("com.example.chat", isActivity = false) { sent = true }
            },
            buildOptions = { null },
        )
        assertFalse(wrongPkg)
        assertFalse(nonActivity)
        assertFalse(sent)
    }

    @Test
    fun fallsBackCleanlyWhenPendingIntentIsCanceledOrBlocked() {
        var dismissed = false
        for (ex in listOf(
            PendingIntent.CanceledException("expired"),
            SecurityException("oem app lock"),
            IllegalStateException("background launch restricted"),
        )) {
            val ok = NotificationDeepLink.openWith(
                pkg = "com.example.chat",
                key = "k",
                displayId = 5,
                lookup = {
                    NotificationDeepLink.Target("com.example.chat", true, Notification.FLAG_AUTO_CANCEL) { throw ex }
                },
                dismiss = { dismissed = true },
                buildOptions = { null },
            )
            assertFalse("expected graceful fallback for ${ex::class.simpleName}", ok)
        }
        assertFalse(dismissed)
    }
}
