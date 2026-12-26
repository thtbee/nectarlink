// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import app.nectarlink.core.MirrorEndReason
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's log says why its screen stopped going to the PC (#1113). */
class MirrorEndReasonTest {
    @Test
    fun closedHereItIsWhyTheSessionWasStopped() {
        // The PC asked: the helper's socket closing after that isn't a failure.
        assertEquals(
            MirrorEndReason.STOPPED_BY_VIEWER,
            MirrorService.elevatedEndReason(
                closedHere = true,
                stoppedFor = MirrorEndReason.STOPPED_BY_VIEWER,
                seen = MirrorEndReason.CAPTURE_FAILED,
            ),
        )
        assertEquals(
            MirrorEndReason.STOPPED,
            MirrorService.elevatedEndReason(closedHere = true, stoppedFor = null, seen = MirrorEndReason.CAPTURE_ENDED),
        )
    }

    @Test
    fun endedByItselfItIsWhatTheStreamSaw() {
        // The helper's stream ended or failed while this session still wanted it.
        assertEquals(
            MirrorEndReason.CAPTURE_ENDED,
            MirrorService.elevatedEndReason(closedHere = false, stoppedFor = null, seen = MirrorEndReason.CAPTURE_ENDED),
        )
        assertEquals(
            MirrorEndReason.BAD_PACKET,
            MirrorService.elevatedEndReason(
                closedHere = false,
                stoppedFor = MirrorEndReason.STOPPED_HERE,
                seen = MirrorEndReason.BAD_PACKET,
            ),
        )
        // The stream to the PC closed first: the core already logged why.
        assertEquals(
            MirrorEndReason.STOPPED,
            MirrorService.elevatedEndReason(closedHere = false, stoppedFor = null, seen = null),
        )
    }

    @Test
    fun deliberateStopOrPcCloseNeverFallsBackToConsent() {
        for (reason in listOf(
            MirrorEndReason.BANKING_PAUSE,
            MirrorEndReason.STOPPED_HERE,
            MirrorEndReason.STOPPED_BY_VIEWER,
            MirrorEndReason.REPLACED,
        )) {
            assertEquals(
                reason,
                MirrorService.elevatedEndReason(
                    closedHere = true,
                    stoppedFor = reason,
                    seen = MirrorEndReason.CAPTURE_FAILED,
                ),
            )
            assertFalse(
                MirrorService.shouldFallbackToConsent(
                    closedHere = true,
                    gotConfig = false,
                    streamClosed = false,
                    samePc = true,
                ),
            )
        }
        assertFalse(
            MirrorService.shouldFallbackToConsent(
                closedHere = false,
                gotConfig = false,
                streamClosed = true,
                samePc = true,
            ),
        )
        assertFalse(
            MirrorService.shouldFallbackToConsent(
                closedHere = false,
                gotConfig = true,
                streamClosed = false,
                samePc = true,
            ),
        )
        assertFalse(
            MirrorService.shouldFallbackToConsent(
                closedHere = false,
                gotConfig = false,
                streamClosed = false,
                samePc = false,
            ),
        )
        assertFalse(
            MirrorService.shouldFallbackToConsent(
                closedHere = false,
                gotConfig = false,
                streamClosed = false,
                samePc = true,
                hasPendingReplacement = true,
            ),
        )
    }

    @Test
    fun helperFailureBeforeConfigFallsBackToConsentForActivePc() {
        assertTrue(
            MirrorService.shouldFallbackToConsent(
                closedHere = false,
                gotConfig = false,
                streamClosed = false,
                samePc = true,
            ),
        )
    }
}
