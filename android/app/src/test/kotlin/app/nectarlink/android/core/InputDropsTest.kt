// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

import app.nectarlink.core.NectarlinkException
import kotlinx.coroutines.CancellationException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class InputDropsTest {

    @Test
    fun `the first drop makes a line and the rest wait ten seconds`() {
        val limiter = InputDropLimiter()
        assertEquals(1L, limiter.note("pc", "control", "denied", 1_000))
        for (t in listOf(1_001L, 5_000L, 10_999L)) {
            assertNull(limiter.note("pc", "control", "denied", t))
        }
        // The three held back and this one.
        assertEquals(4L, limiter.note("pc", "control", "denied", 11_000))
        assertNull(limiter.note("pc", "control", "denied", 12_000))
        assertEquals(2L, limiter.note("pc", "control", "denied", 21_000))
    }

    @Test
    fun `each pc kind and reason has its own line`() {
        val limiter = InputDropLimiter()
        assertEquals(1L, limiter.note("pc", "screen", "no_frame", 0))
        assertEquals(1L, limiter.note("pc", "screen", "pc_offline", 0))
        assertEquals(1L, limiter.note("pc", "control", "no_frame", 0))
        assertEquals(1L, limiter.note("other", "screen", "no_frame", 0))
        assertNull(limiter.note("pc", "screen", "no_frame", 1))
    }

    @Test
    fun `node failures are named by kind`() {
        assertEquals("denied", InputDrops.failureReason(NectarlinkException.Denied()))
        assertEquals("unsupported", InputDrops.failureReason(NectarlinkException.Unsupported()))
        assertEquals("pc_offline", InputDrops.failureReason(NectarlinkException.Offline()))
        assertEquals("not_paired", InputDrops.failureReason(NectarlinkException.NotPaired()))
        assertEquals("timeout", InputDrops.failureReason(NectarlinkException.Timeout()))
        assertEquals("network", InputDrops.failureReason(NectarlinkException.Network("reset")))
        assertEquals("error", InputDrops.failureReason(NectarlinkException.Declined()))
        assertEquals("app_error", InputDrops.failureReason(IllegalStateException("x")))
        assertEquals("app_error", InputDrops.failureReason(CancellationException("x")))
    }

    @Test
    fun `the screen names the first check that stops input`() {
        fun reason(
            controls: Boolean = true,
            viewing: Boolean = true,
            online: Boolean = true,
            failed: Boolean = false,
            frame: Boolean = true,
            switching: Boolean = false,
            secure: Boolean = false,
        ) = InputDrops.screenBlockedReason(controls, viewing, online, failed, frame, switching, secure)

        assertNull(reason())
        assertEquals("view_only", reason(controls = false))
        assertEquals("not_viewing", reason(viewing = false))
        assertEquals("pc_offline", reason(online = false))
        assertEquals("capture_failed", reason(failed = true))
        assertEquals("no_frame", reason(frame = false))
        assertEquals("switching_screen", reason(switching = true))
        assertEquals("secure_screen", reason(secure = true))
        assertEquals("not_viewing", reason(viewing = false, online = false, frame = false))
    }
}
