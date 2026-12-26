// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.service

import app.nectarlink.android.mirror.MirrorRequest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PcAutoStartTest {
    private val request = PcAutoStart.Pending(PcAutoStart.Kind.WEBCAM, "pc", at = 100_000L)

    @Test
    fun `a request that just came in is taken once`() {
        PcAutoStart.offer(request)
        assertEquals(request, PcAutoStart.take(now = 105_000L))
        assertNull(PcAutoStart.take(now = 105_000L))
    }

    @Test
    fun `a stale request starts nothing`() {
        PcAutoStart.offer(request)
        assertNull(PcAutoStart.take(now = 116_000L))
        // Nothing waits after it either.
        assertNull(PcAutoStart.take(now = 105_000L))
    }

    @Test
    fun `nothing is taken without a request`() {
        assertNull(PcAutoStart.take(now = 0L))
    }

    @Test
    fun `a mirror request keeps what the PC asked for`() {
        val mirror = MirrorRequest("pc", 1920, 60, 8_000_000, audio = true)
        val waiting = PcAutoStart.Pending(PcAutoStart.Kind.MIRROR, "pc", at = 100_000L, mirror = mirror, pcName = "Desk")
        PcAutoStart.offer(waiting)
        val taken = PcAutoStart.take(now = 101_000L)
        assertEquals(mirror, taken?.mirror)
        assertEquals("Desk", taken?.pcName)
    }

    @Test
    fun `a mirror request that opened isn't asked about again`() {
        val waiting = PcAutoStart.Pending(PcAutoStart.Kind.MIRROR, "pc", at = 100_000L)
        PcAutoStart.offer(waiting)
        PcAutoStart.take(now = 101_000L)
        // The notification's fallback finds it gone.
        assertFalse(PcAutoStart.takeIf(waiting))
    }

    @Test
    fun `a mirror request that didn't open is asked about once`() {
        val waiting = PcAutoStart.Pending(PcAutoStart.Kind.MIRROR, "pc", at = 100_000L)
        PcAutoStart.offer(waiting)
        assertTrue(PcAutoStart.takeIf(waiting))
        assertFalse(PcAutoStart.takeIf(waiting))
        assertNull(PcAutoStart.take(now = 101_000L))
    }

    @Test
    fun `a newer request isn't taken for an older one`() {
        val older = PcAutoStart.Pending(PcAutoStart.Kind.MIRROR, "pc", at = 100_000L)
        val newer = PcAutoStart.Pending(PcAutoStart.Kind.MIRROR, "pc", at = 100_500L)
        PcAutoStart.offer(older)
        PcAutoStart.offer(newer)
        assertFalse(PcAutoStart.takeIf(older))
        assertEquals(newer, PcAutoStart.take(now = 101_000L))
    }
}
