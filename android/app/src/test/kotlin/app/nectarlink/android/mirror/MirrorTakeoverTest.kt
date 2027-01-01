// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.content.pm.ServiceInfo
import android.os.Build
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The same PC going from its sound alone to the screen takes over, with no consent prompt (#893). */
class MirrorTakeoverTest {
    @Test
    fun nothingRunningStartsNow() {
        assertEquals(ElevatedStart.Now, MirrorService.elevatedStart(null, running = false, requestPc = "pc"))
    }

    @Test
    fun theSamePcsSessionIsTakenOver() {
        assertEquals(ElevatedStart.AfterCurrent, MirrorService.elevatedStart("pc", running = true, requestPc = "pc"))
    }

    @Test
    fun anotherPcsSessionIsLeftAlone() {
        assertEquals(ElevatedStart.No, MirrorService.elevatedStart("other", running = true, requestPc = "pc"))
        // Running but not yet tied to a PC: not ours to stop.
        assertEquals(ElevatedStart.No, MirrorService.elevatedStart(null, running = true, requestPc = "pc"))
    }

    @Test
    fun onlyTheOldSessionsLateStopIsIgnored() {
        val at = 10_000L
        // The new session started after the takeover; a stop for that PC soon after is the old one's.
        assertTrue(MirrorService.lateStop("pc", at, "pc", startedAt = at + 50, now = at + 400))
        // Another PC's stop, a stop long after, or a session older than the takeover is a real stop.
        assertFalse(MirrorService.lateStop("pc", at, "other", startedAt = at + 50, now = at + 400))
        assertFalse(MirrorService.lateStop("pc", at, "pc", startedAt = at + 50, now = at + MirrorService.LATE_STOP_MS))
        assertFalse(MirrorService.lateStop("pc", at, "pc", startedAt = at - 1, now = at + 400))
        assertFalse(MirrorService.lateStop(null, null, "pc", startedAt = at, now = at))
    }

    @Test
    fun thePhonesSoundAloneDoesNotCountAsItsScreen() {
        // A PC's typing ends with the screen, and goes on when only the sound stops.
        val screen = MirrorSession(active = true, pcId = "pc")
        assertTrue(MirrorService.sharesScreen(screen, "pc"))
        assertFalse(MirrorService.sharesScreen(screen, "other"))
        assertFalse(MirrorService.sharesScreen(screen.copy(soundOnly = true), "pc"))
        assertFalse(MirrorService.sharesScreen(MirrorSession(), "pc"))
    }

    @Test
    fun fallbackForegroundUsesConnectedDeviceOnApi29Plus() {
        assertEquals(
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
            MirrorService.fallbackForegroundType(Build.VERSION_CODES.Q),
        )
        assertEquals(0, MirrorService.fallbackForegroundType(Build.VERSION_CODES.P))
    }
}
