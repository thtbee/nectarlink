// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import app.nectarlink.android.clipboard.StartupClipboardSync.Candidate
import app.nectarlink.android.clipboard.StartupClipboardSync.Decision
import app.nectarlink.android.clipboard.StartupClipboardSync.Gate
import app.nectarlink.android.clipboard.StartupClipboardSync.LastSynced
import app.nectarlink.android.clipboard.StartupClipboardSync.SkipReason
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class StartupClipboardSyncTest {

    private fun clip(
        text: String = "copied before start",
        html: String? = null,
        sensitive: Boolean = false,
        own: Boolean = false,
        timestampMs: Long = 2_000L,
    ) = Candidate(text = text, html = html, sensitive = sensitive, own = own, timestampMs = timestampMs)

    @Test
    fun withoutElevatedNothingSyncs() {
        val decision = StartupClipboardSync.decide(
            elevatedRunning = false,
            sharingEnabled = true,
            candidate = clip(),
            lastSynced = LastSynced(),
            recentEcho = false,
            syncPasswords = false,
        )
        assertEquals(Decision.Skip(SkipReason.ELEVATED_NOT_RUNNING), decision)
    }

    @Test
    fun withSharingOffNothingSyncs() {
        val decision = StartupClipboardSync.decide(
            elevatedRunning = true,
            sharingEnabled = false,
            candidate = clip(),
            lastSynced = LastSynced(),
            recentEcho = false,
            syncPasswords = false,
        )
        assertEquals(Decision.Skip(SkipReason.SHARING_OFF), decision)
    }

    @Test
    fun emptyOrBlankClipIsSkipped() {
        assertEquals(
            Decision.Skip(SkipReason.EMPTY),
            StartupClipboardSync.decide(true, true, null, LastSynced(), recentEcho = false, syncPasswords = false),
        )
        assertEquals(
            Decision.Skip(SkipReason.EMPTY),
            StartupClipboardSync.decide(true, true, clip(text = "   \n\t "), LastSynced(), recentEcho = false, syncPasswords = false),
        )
    }

    @Test
    fun ownClipAndRecentEchoNeverLoop() {
        assertEquals(
            Decision.Skip(SkipReason.OWN_CLIP),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "from pc", own = true, timestampMs = 9_000L),
                lastSynced = LastSynced(timestampMs = 1_000L, contentHash = null),
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.RECENT_ECHO),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "from pc", own = false, timestampMs = 9_000L),
                lastSynced = LastSynced(timestampMs = 1_000L, contentHash = null),
                recentEcho = true,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun playNeverCatchesUpSensitiveClipsEvenWithPasswordSharing() {
        assertEquals(
            Decision.Skip(SkipReason.SENSITIVE_DISABLED),
            StartupClipboardSync.decide(true, true, clip(text = "private", sensitive = true), LastSynced(),
                recentEcho = false, syncPasswords = true, play = true),
        )
    }

    @Test
    fun sensitiveClipRespectsSyncPasswordsSetting() {
        assertEquals(
            Decision.Skip(SkipReason.SENSITIVE_DISABLED),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "hunter2", html = "<b>hunter2</b>", sensitive = true, timestampMs = 5_000L),
                lastSynced = LastSynced(timestampMs = 1_000L),
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        assertEquals(
            Decision.SyncSensitive("hunter2"),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "hunter2", html = "<b>hunter2</b>", sensitive = true, timestampMs = 5_000L),
                lastSynced = LastSynced(timestampMs = 1_000L),
                recentEcho = false,
                syncPasswords = true,
            ),
        )
    }

    @Test
    fun newerClipSyncsLikeAFreshCopyAndNormalizesBlankHtml() {
        val last = LastSynced(
            timestampMs = 1_000L,
            contentHash = StartupClipboardSync.contentHash("older", null),
        )
        assertEquals(
            Decision.SyncText("fresh text", "<b>fresh</b>"),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "fresh text", html = "<b>fresh</b>", timestampMs = 2_000L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        assertEquals(
            Decision.SyncText("plain only", null),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "plain only", html = "   ", timestampMs = 2_000L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun clipOlderThanOrEqualToLastSyncedIsSkipped() {
        val last = LastSynced(
            timestampMs = 5_000L,
            contentHash = StartupClipboardSync.contentHash("something else", null),
        )
        assertEquals(
            Decision.Skip(SkipReason.NOT_NEWER),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "stale clip", timestampMs = 4_999L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        assertEquals(
            Decision.Skip(SkipReason.NOT_NEWER),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "same millisecond", timestampMs = 5_000L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun identicalContentIsSkippedEvenWithNewerTimestampOrDifferentLineEndings() {
        val last = LastSynced(
            timestampMs = 1_000L,
            contentHash = StartupClipboardSync.contentHash("line1\nline2", null),
        )
        assertEquals(
            Decision.Skip(SkipReason.SAME_CONTENT),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "line1\r\nline2", html = null, timestampMs = 9_000L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        // Rich HTML for the same plain text is distinct content and syncs when newer.
        assertEquals(
            Decision.SyncText("line1\nline2", "<p>line1</p>"),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "line1\nline2", html = "<p>line1</p>", timestampMs = 9_000L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun missingClipTimestampFallsBackToContentComparison() {
        val last = LastSynced(
            timestampMs = 5_000L,
            contentHash = StartupClipboardSync.contentHash("already synced", null),
        )
        assertEquals(
            Decision.Skip(SkipReason.SAME_CONTENT),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "already synced", timestampMs = 0L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
        assertEquals(
            Decision.SyncText("new without timestamp", null),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "new without timestamp", timestampMs = 0L),
                lastSynced = last,
                recentEcho = false,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun firstSyncWithNoHistorySyncsCurrentClip() {
        assertEquals(
            Decision.SyncText("first copy", null),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "first copy", timestampMs = 1_700_000_000_000L),
                lastSynced = LastSynced(),
                recentEcho = false,
                syncPasswords = false,
            ),
        )
    }

    @Test
    fun contentHashSeparatesTextAndHtmlAndNormalizesLineEndings() {
        assertEquals(
            StartupClipboardSync.contentHash("a\r\nb", "<p>x</p>"),
            StartupClipboardSync.contentHash("a\nb", "<p>x</p>"),
        )
        assertEquals(
            StartupClipboardSync.contentHash("a", null),
            StartupClipboardSync.contentHash("a", "   "),
        )
        assertNotEquals(
            StartupClipboardSync.contentHash("ab", null),
            StartupClipboardSync.contentHash("a", "b"),
        )
    }

    @Test
    fun effectiveLastSyncedSeedsFromHistoryOnlyWhenUnset() {
        val seeded = StartupClipboardSync.effectiveLastSynced(
            persisted = LastSynced(),
            latestHistoryTimestampSec = 1_700_000_000L,
            latestHistoryText = "from before upgrade",
        )
        assertEquals(1_700_000_000_999L, seeded.timestampMs)
        assertEquals(StartupClipboardSync.contentHash("from before upgrade", null), seeded.contentHash)

        // A clip copied inside that same second is not newer than the seeded history entry.
        assertEquals(
            Decision.Skip(SkipReason.NOT_NEWER),
            StartupClipboardSync.decide(
                elevatedRunning = true,
                sharingEnabled = true,
                candidate = clip(text = "other", timestampMs = 1_700_000_000_500L),
                lastSynced = seeded,
                recentEcho = false,
                syncPasswords = false,
            ),
        )

        // Persisted state always wins over history once recorded.
        val persisted = LastSynced(timestampMs = 5_000L, contentHash = "abc")
        assertEquals(
            persisted,
            StartupClipboardSync.effectiveLastSynced(
                persisted = persisted,
                latestHistoryTimestampSec = 9_999L,
                latestHistoryText = "newer history",
            ),
        )

        // Missing or zero history keeps LastSynced empty.
        val empty = StartupClipboardSync.effectiveLastSynced(LastSynced(), null, null)
        assertEquals(0L, empty.timestampMs)
        assertNull(empty.contentHash)
    }

    @Test
    fun gateRunsOncePerRunAndHelperGenerationAndWaitsBrieflyForPc() {
        val gate = Gate(connectWindowMs = 30_000L)
        gate.onCoreStarted(1L)

        // Without Elevated nothing runs and no window is consumed.
        assertFalse(gate.beginAttempt(1L, 0L, elevatedRunning = false, hasOnlineTarget = true, nowElapsedMs = 1_000L))

        // Helper connects before any PC is online: opens window, waits.
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = false, nowElapsedMs = 1_000L))

        // PC connects 2 seconds later: single read begins.
        assertTrue(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 3_000L))
        // Concurrent second trigger is ignored while in flight.
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 3_001L))
        gate.finishAttempt(1L, 1L, settled = true)

        // Already settled for (1, 1): a second PC connecting later doesn't re-read.
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 4_000L))

        // Helper reconnects with a new generation: eligible once again.
        assertTrue(gate.beginAttempt(1L, 2L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 60_000L))
        gate.finishAttempt(1L, 2L, settled = true)
        assertFalse(gate.beginAttempt(1L, 2L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 61_000L))

        // Core restarts while the same helper generation is running: eligible once again.
        gate.onCoreStarted(2L)
        assertTrue(gate.beginAttempt(2L, 2L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 70_000L))
        gate.finishAttempt(2L, 2L, settled = true)
    }

    @Test
    fun gateExpiresWindowWhenNoPcConnectsInTime() {
        val gate = Gate(connectWindowMs = 30_000L)
        gate.onCoreStarted(1L)

        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = false, nowElapsedMs = 1_000L))
        // Hours later a PC finally connects: window expired, do not ambush the PC clipboard.
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 100_000L))
        assertTrue(gate.isSettled(1L, 1L))
    }

    @Test
    fun gateLiveActivityCancelsPendingAndInFlightStartupSync() {
        val gate = Gate(connectWindowMs = 30_000L)
        gate.onCoreStarted(1L)

        // Helper connects, PC not online yet; then a live copy arrives.
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = false, nowElapsedMs = 1_000L))
        gate.onLiveActivity(helperGeneration = 1L)
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 2_000L))

        // On a new helper generation, an incoming PC clip arrives while a read is in flight.
        assertTrue(gate.beginAttempt(1L, 2L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 5_000L))
        assertFalse(gate.isSettled(1L, 2L))
        gate.onLiveActivity(helperGeneration = 2L)
        assertTrue(gate.isSettled(1L, 2L))
        gate.finishAttempt(1L, 2L, settled = true)
    }

    @Test
    fun gateRetriesAfterUnavailableRead() {
        val gate = Gate(connectWindowMs = 30_000L)
        gate.onCoreStarted(1L)

        assertTrue(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 1_000L))
        // Helper failed to answer: not settled, so a retry inside the window can try again.
        gate.finishAttempt(1L, 1L, settled = false)
        assertTrue(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 2_000L))
        gate.finishAttempt(1L, 1L, settled = true)
        assertFalse(gate.beginAttempt(1L, 1L, elevatedRunning = true, hasOnlineTarget = true, nowElapsedMs = 3_000L))
    }
}
