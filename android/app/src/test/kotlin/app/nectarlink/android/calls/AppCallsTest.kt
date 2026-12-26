// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.calls

import android.app.Application
import android.app.Notification
import android.os.Process
import android.service.notification.StatusBarNotification
import app.nectarlink.core.Call
import app.nectarlink.core.CallPhase
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.ConscryptMode

/** Calls in other apps, followed through their notifications. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
@ConscryptMode(ConscryptMode.Mode.OFF)
class AppCallsTest {
    private val context = RuntimeEnvironment.getApplication()
    private val reported = mutableListOf<Call>()
    private val calls = AppCalls(context) { reported += it }

    @Suppress("DEPRECATION")
    private fun ringing(pkg: String, id: Int): StatusBarNotification {
        val notification = Notification.Builder(context, "calls")
            .setCategory(Notification.CATEGORY_CALL)
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "Decline", null).build())
            .addAction(Notification.Action.Builder(null, "Answer", null).build())
            .build()
        return StatusBarNotification(pkg, pkg, id, null, Process.myUid(), 0, 0, notification, Process.myUserHandle(), 1L)
    }

    private fun post(sbn: StatusBarNotification) = calls.posted(sbn, "Ann", { null }, "Chat")

    @Test
    fun `a call that ended while notifications weren't read ends when they are again`() {
        val gone = ringing("com.example.one", 1)
        val going = ringing("com.example.two", 2)
        assertTrue(calls.isAppCall(gone))
        post(gone)
        post(going)
        assertEquals(listOf(CallPhase.RINGING, CallPhase.RINGING), reported.map { it.state })

        reported.clear()
        calls.keepOnly(setOf(going.key))
        assertEquals(CallPhase.ENDED, reported.single().state)
        assertTrue("nobody answered it", reported.single().missed)

        // The next call from that app is a call of its own.
        reported.clear()
        post(ringing("com.example.one", 3))
        assertEquals(CallPhase.RINGING, reported.single().state)

        reported.clear()
        calls.keepOnly(emptySet())
        assertEquals(listOf(CallPhase.ENDED, CallPhase.ENDED), reported.map { it.state })
    }

    @Test
    fun `only the call category or a call style can be a call`() {
        assertTrue(AppCallRules.mayBeCall("call", AppCallRules.CALL_TYPE_NONE))
        assertTrue(AppCallRules.mayBeCall(null, AppCallRules.CALL_TYPE_ONGOING))
        assertFalse(AppCallRules.mayBeCall("msg", AppCallRules.CALL_TYPE_NONE))
        assertFalse(AppCallRules.mayBeCall(null, AppCallRules.CALL_TYPE_NONE))
    }
}
