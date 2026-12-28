// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.FfiQueueFile
import app.nectarlink.core.FfiQueueItem
import app.nectarlink.core.FfiNotSent
import app.nectarlink.core.FfiQueueKind
import app.nectarlink.core.FfiQueueStatus
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** A clip that didn't get to the PC (#1197): sent again once while it's back, unless it's old news. */
class ClipboardResendTest {

    private val now = 1_800_000_000_000L
    private val failed = FfiQueueStatus.Failed(FfiNotSent.Unreachable)

    private fun clip(
        id: String,
        status: FfiQueueStatus,
        createdAtMs: Long,
        peerId: String = "pc",
        kind: FfiQueueKind = FfiQueueKind.CLIPBOARD,
    ) = QueueItemUi(
        id = id,
        peerId = peerId,
        peerName = "Desk",
        kind = kind,
        title = "copied $id",
        detail = "",
        totalBytes = 8L,
        createdAtMs = createdAtMs,
        expiresAtMs = createdAtMs + 24 * 60 * 60 * 1000L,
        attempts = 0,
        status = status,
        why = (status as? FfiQueueStatus.Failed)?.why,
    )

    private fun plan(
        queue: List<QueueItemUi>,
        lastSentAtMs: Long? = null,
        resent: Set<String> = emptySet(),
        mayResend: Boolean = true,
    ) = ClipboardResend.plan(queue, "pc", now, lastSentAtMs, resent, mayResend)

    @Test
    fun aFreshFailedClipGoesAgainWhenThePcIsBack() {
        val result = plan(listOf(clip("a", failed, now - 30_000L)))
        assertEquals("a", result.resend)
        assertTrue(result.drop.isEmpty())
    }

    @Test
    fun onlyOncePerConnection() {
        val result = plan(listOf(clip("a", failed, now - 30_000L)), resent = setOf("a"))
        assertTrue("it waits for Resend or Dismiss", result.isEmpty)
    }

    @Test
    fun notWhileThePcIsAway() {
        val result = plan(listOf(clip("a", failed, now - 30_000L)), mayResend = false)
        assertTrue(result.isEmpty)
    }

    @Test
    fun onlyTheNewestGoesAndTheOlderOnesComeOff() {
        val result = plan(
            listOf(
                clip("old", failed, now - 120_000L),
                clip("image", failed, now - 60_000L, kind = FfiQueueKind.CLIPBOARD_IMAGE),
                clip("new", failed, now - 10_000L),
            ),
        )
        assertEquals("new", result.resend)
        assertEquals(listOf("old", "image"), result.drop)
    }

    @Test
    fun theQueueOrderBreaksATie() {
        val result = plan(listOf(clip("first", failed, now - 5_000L), clip("second", failed, now - 5_000L)))
        assertEquals("second", result.resend)
        assertEquals(listOf("first"), result.drop)
    }

    @Test
    fun somethingNewerAlreadySentDropsIt() {
        val result = plan(listOf(clip("a", failed, now - 30_000L)), lastSentAtMs = now - 1_000L)
        assertNull(result.resend)
        assertEquals(listOf("a"), result.drop)
    }

    @Test
    fun aSendThatStartedBeforeItWasQueuedDoesntCount() {
        // The send that queued it started a moment before the queue stamped it.
        val result = plan(listOf(clip("a", failed, now - 30_000L)), lastSentAtMs = now - 30_000L)
        assertEquals("a", result.resend)
    }

    @Test
    fun anOldClipIsDroppedRatherThanPasted() {
        val result = plan(listOf(clip("a", failed, now - ClipboardResend.FRESH_MS - 1L)))
        assertNull(result.resend)
        assertEquals(listOf("a"), result.drop)
    }

    @Test
    fun anExpiredClipIsDropped() {
        val result = plan(listOf(clip("a", FfiQueueStatus.Expired(FfiNotSent.ExpiredDay), now - 10_000L)))
        assertNull(result.resend)
        assertEquals(listOf("a"), result.drop)
    }

    @Test
    fun aWaitingClipIsTheCoresToSendAndReplacesOlderFailedOnes() {
        val result = plan(listOf(clip("failed", failed, now - 60_000L), clip("waiting", FfiQueueStatus.Waiting, now - 1_000L)))
        assertNull(result.resend)
        assertEquals(listOf("failed"), result.drop)
    }

    @Test
    fun oneOnItsWayIsLeftAlone() {
        val result = plan(listOf(clip("sending", FfiQueueStatus.Sending, now - 60_000L), clip("waiting", FfiQueueStatus.Waiting, now - 1_000L)))
        assertTrue(result.isEmpty)
    }

    @Test
    fun otherPcsAndOtherKindsAreNotTouched() {
        val link = clip("link", failed, now - 10_000L, kind = FfiQueueKind.LINK)
        val elsewhere = clip("elsewhere", failed, now - 10_000L, peerId = "laptop")
        assertTrue(plan(listOf(link, elsewhere)).isEmpty)
    }

    @Test
    fun withoutResendingItStillDropsWhatANewerClipReplaced() {
        val result = plan(
            listOf(clip("a", failed, now - 30_000L)),
            lastSentAtMs = now - 1_000L,
            mayResend = false,
        )
        assertEquals(listOf("a"), result.drop)
    }

    @Test
    fun queueTimesFromTheCoreAreAlreadyMilliseconds() {
        val raw = FfiQueueItem(
            id = "q",
            seq = 1L,
            deviceId = "pc",
            deviceName = "Desk",
            kind = FfiQueueKind.CLIPBOARD,
            status = FfiQueueStatus.Waiting,
            createdAt = now,
            expiresAt = now + 86_400_000L,
            attempts = 0u,
            title = "note",
            detail = "",
            bytesTotal = 4uL,
            bytesDone = 0uL,
            filesTotal = 0u,
            filesDone = 0u,
            files = emptyList(),
        )
        assertEquals(now, raw.toUi().createdAtMs)
        assertEquals(now + 86_400_000L, raw.toUi().expiresAtMs)
    }

    @Test
    fun filesAreListedToCancelAloneOnlyBeforeTheyGo() {
        val file = { name: String ->
            FfiQueueFile(path = "/p/$name", uri = null, name = name, folder = null, size = 1uL, mtimeMs = 0L, staged = false)
        }
        val raw = FfiQueueItem(
            id = "q",
            seq = 1L,
            deviceId = "pc",
            deviceName = "Desk",
            kind = FfiQueueKind.FILES,
            status = FfiQueueStatus.Waiting,
            createdAt = now,
            expiresAt = 0L,
            attempts = 0u,
            title = "0.jpg (+299 more)",
            detail = "300 files",
            bytesTotal = 300uL,
            bytesDone = 0uL,
            filesTotal = 300u,
            filesDone = 0u,
            files = (0 until 300).map { file("$it.jpg") },
            started = false,
        )
        val ui = raw.toUi()
        assertEquals(LISTED_QUEUE_FILES, ui.fileNames.size)
        assertEquals("0.jpg", ui.fileNames.first())
        assertEquals(listOf("/p/0.jpg", "/p/1.jpg"), ui.firstTargets)
        assertEquals(emptyList<String>(), raw.copy(started = true).toUi().fileNames)
        assertEquals(emptyList<String>(), raw.copy(status = FfiQueueStatus.Sending).toUi().fileNames)
        assertEquals(emptyList<String>(), raw.copy(files = listOf(file("a.jpg"))).toUi().fileNames)
    }
}
