// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.android.links.LinkNotifications
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class CoreHandleSafetyTest {
    @Test
    fun `runEventAction catches NullPointerException and records named tag`() = runBlocking {
        val caught = mutableListOf<Pair<String, Exception>>()
        val npe = NullPointerException("platform returned null")

        runEventAction(
            where = "Core.handle.ClipboardReceived",
            onCaught = { where, err -> caught += where to err },
        ) {
            throw npe
        }

        assertEquals(1, caught.size)
        assertEquals("Core.handle.ClipboardReceived", caught[0].first)
        assertSame(npe, caught[0].second)
    }

    @Test
    fun `runEventAction rethrows CancellationException without recording`() = runBlocking {
        val caught = mutableListOf<String>()
        val cancel = CancellationException("cancelled")

        val thrown = runCatching {
            runEventAction(
                where = "Core.handle.ClipboardReceived",
                onCaught = { where, _ -> caught += where },
            ) {
                throw cancel
            }
        }.exceptionOrNull()

        assertSame(cancel, thrown)
        assertTrue(caught.isEmpty())
    }

    @Test
    fun `runEventAction lets fatal errors propagate without recording`() = runBlocking {
        val caught = mutableListOf<String>()
        val oom = OutOfMemoryError("heap full")

        val thrown = runCatching {
            runEventAction(
                where = "Core.handle.ClipboardReceived",
                onCaught = { where, _ -> caught += where },
            ) {
                throw oom
            }
        }.exceptionOrNull()

        assertSame(oom, thrown)
        assertTrue(caught.isEmpty())
    }

    @Test
    fun `clip suggestion notification returns false when PendingIntent is null`() {
        var builtNotification = false
        var notified = false

        val ok = LinkNotifications.postClipSuggestionSafely<String, String, String>(
            buildIntent = { "intent" },
            buildPendingIntent = { null },
            buildNotification = {
                builtNotification = true
                "notification"
            },
            notify = { notified = true },
        )

        assertFalse(ok)
        assertFalse(builtNotification)
        assertFalse(notified)
    }

    @Test
    fun `clip suggestion notification returns false when platform call throws NullPointerException`() {
        assertFalse(
            LinkNotifications.postClipSuggestionSafely(
                buildIntent = { throw NullPointerException("resolveActivity failed") },
                buildPendingIntent = { it },
                buildNotification = { it },
                notify = {},
            ),
        )
        assertFalse(
            LinkNotifications.postClipSuggestionSafely(
                buildIntent = { "intent" },
                buildPendingIntent = { throw NullPointerException("PendingIntent.getActivity failed") },
                buildNotification = { it },
                notify = {},
            ),
        )
        assertFalse(
            LinkNotifications.postClipSuggestionSafely(
                buildIntent = { "intent" },
                buildPendingIntent = { "pending" },
                buildNotification = { throw NullPointerException("Builder.build failed") },
                notify = {},
            ),
        )
    }

    @Test
    fun `clip suggestion notification posts when all steps succeed`() {
        var delivered: String? = null

        val ok = LinkNotifications.postClipSuggestionSafely(
            buildIntent = { "intent" },
            buildPendingIntent = { "$it:pending" },
            buildNotification = { "$it:notification" },
            notify = { delivered = it },
        )

        assertTrue(ok)
        assertEquals("intent:pending:notification", delivered)
    }
}
