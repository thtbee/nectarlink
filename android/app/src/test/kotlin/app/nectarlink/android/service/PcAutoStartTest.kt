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

    /** What [PcAutoStart.openOrAsk] does with a helper that says [opens], and how often it asked. */
    private class Tried(kind: PcAutoStart.Kind, opens: Boolean) {
        var asked = 0
        var overdue: () -> Unit = {}
        val waiting = PcAutoStart.Pending(kind, "pc", at = 100_000L, ask = { asked++ })

        init {
            PcAutoStart.openOrAsk(waiting, open = { opens }) { delayMs, task ->
                assertEquals(PcAutoStart.OPEN_MS, delayMs)
                overdue = task
            }
        }
    }

    @Test
    fun `a request that starts by itself is never asked about`() {
        val mic = Tried(PcAutoStart.Kind.MIC, opens = true)
        assertEquals("no notification that only flashes by", 0, mic.asked)
        assertEquals(mic.waiting, PcAutoStart.take(now = 100_400L))
        mic.overdue()
        assertEquals(0, mic.asked)
    }

    @Test
    fun `a request the helper can't open is asked about at once`() {
        val mic = Tried(PcAutoStart.Kind.MIC, opens = false)
        assertEquals(1, mic.asked)
        assertNull(PcAutoStart.take(now = 100_400L))
    }

    @Test
    fun `a request whose screen doesn't open is asked about, and still starts if it does later`() {
        val webcam = Tried(PcAutoStart.Kind.WEBCAM, opens = true)
        webcam.overdue()
        assertEquals(1, webcam.asked)
        assertEquals(webcam.waiting, PcAutoStart.take(now = 110_000L))
    }

    @Test
    fun `the camera and the microphone asked for at once both start`() {
        val webcam = Tried(PcAutoStart.Kind.WEBCAM, opens = true)
        val mic = Tried(PcAutoStart.Kind.MIC, opens = true)
        assertEquals(webcam.waiting, PcAutoStart.take(now = 101_000L))
        assertEquals(mic.waiting, PcAutoStart.take(now = 101_000L))
        assertNull(PcAutoStart.take(now = 101_000L))
    }
}
