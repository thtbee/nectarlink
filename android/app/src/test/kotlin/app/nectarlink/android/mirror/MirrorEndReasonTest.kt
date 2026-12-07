// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import app.nectarlink.core.MirrorEndReason
import org.junit.Assert.assertEquals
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
}
