// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.notifications

import android.app.PendingIntent
import android.os.Bundle
import app.nectarlink.core.NotificationFailure
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test

/** Phone-side execution of notification buttons, especially "Mark as read". */
class NotificationActionsTest {

    private fun entry(
        index: Int,
        title: String,
        semantic: Int = 0,
        freeForm: Boolean = false,
        hasIntent: Boolean = true,
        onSend: (reply: String?, options: Bundle?) -> Unit = { _, _ -> },
    ) = NotificationActions.Entry(
        index = index,
        title = title,
        semanticAction = semantic,
        hasFreeFormInput = freeForm,
        hasIntent = hasIntent,
        send = onSend,
    )

    @Test
    fun theAppsOwnNotificationsAreToldFromOthers() {
        val own = "app.nectarlink"
        assertTrue(NotificationActions.isOwn(own, "0|app.nectarlink|1|proximity_ask|10216"))
        assertTrue(NotificationActions.isOwn(own, "10|app.nectarlink|7|null|1010216|g:group"))
        assertFalse(NotificationActions.isOwn(own, "0|com.whatsapp|1|app.nectarlink|10001"))
        assertFalse(NotificationActions.isOwn(own, "0|app.nectarlink.other|1|null|10001"))
        assertFalse(NotificationActions.isOwn(own, "nonsense"))
    }

    @Test
    fun actionSendAlwaysPassesActionStartsOptions() {
        var sentOptions: Bundle? = null
        val sentinel = Bundle()
        val target = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 1000L,
            clearable = true,
            actions = listOf(
                entry(0, "Reply", freeForm = true),
                entry(
                    index = 1,
                    title = "Mark as read",
                    semantic = NotificationActions.SEMANTIC_MARK_AS_READ,
                ) { _, options -> sentOptions = options },
            ),
        )
        val id = NotificationActions.actionId(
            index = 1,
            semanticAction = NotificationActions.SEMANTIC_MARK_AS_READ,
            title = "Mark as read",
            hasFreeFormInput = false,
        )

        NotificationActions.runWith(
            key = target.key,
            action = id,
            reply = null,
            lookup = { target },
            dismiss = {},
            scheduleAfter = { _, _ -> },
            buildOptions = { sentinel },
        )

        assertSame("Every notification action send must receive ActionStarts.options()", sentinel, sentOptions)
    }

    @Test
    fun readIdWithReplyTextGivesNull() {
        var replyFired = false
        var readFired = false
        val actions = listOf(
            entry(0, "Reply", freeForm = true) { _, _ -> replyFired = true },
            entry(
                index = 1,
                title = "Mark as read",
                semantic = NotificationActions.SEMANTIC_MARK_AS_READ,
            ) { _, _ -> readFired = true },
        )

        // An older Windows PC can send Reply with "1:read" plus a half-typed draft when
        // Mark as read is clicked after typing; never route that to the Reply action.
        assertNull(NotificationActions.resolve(actions, "1:read", "half-typed draft"))

        val target = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 1500L,
            clearable = true,
            actions = actions,
        )
        try {
            NotificationActions.runWith(
                key = target.key,
                action = "1:read",
                reply = "half-typed draft",
                lookup = { target },
                dismiss = {},
                scheduleAfter = { _, _ -> },
                buildOptions = { Bundle() },
            )
            fail("expected NotificationFailure.NotFound")
        } catch (_: NotificationFailure.NotFound) {
            // Expected.
        }
        assertFalse("READ id with reply text must not send a reply", replyFired)
        assertFalse("READ id with reply text must not run Mark as read", readFired)
    }

    @Test
    fun plainIndexPointingAtNonReplyWithReplyTextGivesNull() {
        var replyFired = false
        val actions = listOf(
            entry(0, "Reply", freeForm = true) { _, _ -> replyFired = true },
            entry(1, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
        )

        assertNull(NotificationActions.resolve(actions, "1", "half-typed draft"))
        assertNotNull(NotificationActions.resolve(actions, "0", "real reply"))
        assertFalse(replyFired)
    }

    @Test
    fun markAsReadRecoversWhenActionIndicesShiftAfterUpdate() {
        val id = NotificationActions.actionId(
            index = 1,
            semanticAction = NotificationActions.SEMANTIC_MARK_AS_READ,
            title = "Mark as read",
            hasFreeFormInput = false,
        )
        assertEquals("1:read", id)

        var replyFired = false
        var readFired = false
        // Update reordered actions: Mark as read moved to index 0, Reply to index 1.
        val updated = NotificationActions.Target(
            key = "0|org.telegram.messenger|42|null|1000",
            postTime = 2000L,
            clearable = true,
            actions = listOf(
                entry(0, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ) { _, _ ->
                    readFired = true
                },
                entry(1, "Reply", freeForm = true) { _, _ -> replyFired = true },
            ),
        )

        NotificationActions.runWith(
            key = updated.key,
            action = id,
            reply = null,
            lookup = { updated },
            dismiss = {},
            scheduleAfter = { _, _ -> },
            buildOptions = { Bundle() },
        )

        assertTrue("Mark as read should still run after index shift", readFired)
        assertFalse("Reply action must never be fired without reply text", replyFired)
    }

    @Test
    fun markAsReadFallsBackByTitleWhenSemanticActionIsMissing() {
        // Android 8.0-8.1 (API 26-27) and apps like Gmail omit SEMANTIC_ACTION_MARK_AS_READ.
        val id = NotificationActions.actionId(
            index = 0,
            semanticAction = 0,
            title = "Mark as read",
            hasFreeFormInput = false,
        )
        assertEquals("0:read", id)

        var readFired = false
        val updated = NotificationActions.Target(
            key = "0|com.google.android.gm|7|null|1000",
            postTime = 3000L,
            clearable = true,
            actions = listOf(
                entry(0, "Archive"),
                entry(1, "Mark as read") { _, _ -> readFired = true },
            ),
        )

        NotificationActions.runWith(
            key = updated.key,
            action = id,
            reply = null,
            lookup = { updated },
            dismiss = {},
            scheduleAfter = { _, _ -> },
            buildOptions = { null },
        )

        assertTrue(readFired)
    }

    @Test
    fun plainIndexRefusesToFireRemoteInputActionWithoutReplyText() {
        var replyFired = false
        val target = NotificationActions.Target(
            key = "0|com.google.android.apps.messaging|9|null|1000",
            postTime = 4000L,
            clearable = true,
            actions = listOf(
                entry(0, "Reply", freeForm = true) { _, _ -> replyFired = true },
                entry(1, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
            ),
        )

        try {
            NotificationActions.runWith(
                key = target.key,
                action = "0",
                reply = null,
                lookup = { target },
                dismiss = {},
                scheduleAfter = { _, _ -> },
                buildOptions = { Bundle() },
            )
            fail("expected NotificationFailure.NotFound")
        } catch (_: NotificationFailure.NotFound) {
            // Expected.
        }
        assertFalse(replyFired)
    }

    @Test
    fun markAsReadDismissesLeftoverClearableNotificationAfterDelay() {
        var current: NotificationActions.Target? = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 5000L,
            clearable = true,
            actions = listOf(
                entry(0, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
            ),
        )
        val dismissed = mutableListOf<String>()
        var scheduledDelay: Long? = null
        var scheduledTask: (() -> Unit)? = null

        NotificationActions.runWith(
            key = "0|com.whatsapp|1|null|1000",
            action = "0:read",
            reply = null,
            lookup = { current },
            dismiss = { dismissed += it },
            scheduleAfter = { delay, task ->
                scheduledDelay = delay
                scheduledTask = task
            },
            buildOptions = { Bundle() },
        )

        assertTrue("must not dismiss synchronously before the app handles the action", dismissed.isEmpty())
        assertEquals(NotificationActions.MARK_READ_DISMISS_DELAY_MS, scheduledDelay)
        assertNotNull(scheduledTask)

        scheduledTask!!.invoke()
        assertEquals(listOf("0|com.whatsapp|1|null|1000"), dismissed)
    }

    @Test
    fun markAsReadDoesNotDismissIfAppAlreadyClearedOrNewMessageArrived() {
        val original = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 5000L,
            clearable = true,
            actions = listOf(
                entry(0, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
            ),
        )

        // Case 1: app already dismissed it before the delay fires.
        var current: NotificationActions.Target? = original
        val dismissedAlreadyGone = mutableListOf<String>()
        var task: (() -> Unit)? = null
        NotificationActions.runWith(
            key = original.key,
            action = "0:read",
            reply = null,
            lookup = { current },
            dismiss = { dismissedAlreadyGone += it },
            scheduleAfter = { _, t -> task = t },
            buildOptions = { Bundle() },
        )
        current = null
        task!!.invoke()
        assertTrue(dismissedAlreadyGone.isEmpty())

        // Case 2: a newer message reposted the notification with a newer postTime.
        current = original
        val dismissedNewer = mutableListOf<String>()
        task = null
        NotificationActions.runWith(
            key = original.key,
            action = "0:read",
            reply = null,
            lookup = { current },
            dismiss = { dismissedNewer += it },
            scheduleAfter = { _, t -> task = t },
            buildOptions = { Bundle() },
        )
        current = original.copy(postTime = 5400L)
        task!!.invoke()
        assertTrue("must not dismiss a newer message posted to the same key", dismissedNewer.isEmpty())
    }

    @Test
    fun cancelledPendingIntentThrowsNotFoundAndDoesNotScheduleDismiss() {
        val target = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 6000L,
            clearable = true,
            actions = listOf(
                entry(0, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ) { _, _ ->
                    throw PendingIntent.CanceledException()
                },
            ),
        )
        var scheduled = false

        try {
            NotificationActions.runWith(
                key = target.key,
                action = "0:read",
                reply = null,
                lookup = { target },
                dismiss = {},
                scheduleAfter = { _, _ -> scheduled = true },
                buildOptions = { Bundle() },
            )
            fail("expected NotificationFailure.NotFound")
        } catch (_: NotificationFailure.NotFound) {
            // Expected.
        }
        assertFalse(scheduled)
    }

    @Test
    fun replyRecoversWhenReplyActionIndexShifts() {
        val id = NotificationActions.actionId(
            index = 0,
            semanticAction = 0,
            title = "Reply",
            hasFreeFormInput = true,
        )
        assertEquals("0:reply", id)

        var receivedReply: String? = null
        val updated = NotificationActions.Target(
            key = "0|com.whatsapp|1|null|1000",
            postTime = 7000L,
            clearable = true,
            actions = listOf(
                entry(0, "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
                entry(1, "Reply", freeForm = true) { reply, _ -> receivedReply = reply },
            ),
        )

        NotificationActions.runWith(
            key = updated.key,
            action = id,
            reply = "On my way",
            lookup = { updated },
            dismiss = {},
            scheduleAfter = { _, _ -> },
            buildOptions = { Bundle() },
        )

        assertEquals("On my way", receivedReply)
    }

    @Test
    fun resolveMatchesSparseActionsByOriginalIndex() {
        val actions = listOf(
            entry(index = 1, title = "Archive"),
            entry(index = 2, title = "Mark as read", semantic = NotificationActions.SEMANTIC_MARK_AS_READ),
            entry(index = 3, title = "Reply", freeForm = true),
        )

        assertNull("skipped null slot 0 must not match list element at position 0", NotificationActions.resolve(actions, "0", null))
        assertEquals("Archive", NotificationActions.resolve(actions, "1", null)?.title)
        assertEquals("Mark as read", NotificationActions.resolve(actions, "2:read", null)?.title)
        assertEquals("Reply", NotificationActions.resolve(actions, "3:reply", "On my way")?.title)
    }
}
