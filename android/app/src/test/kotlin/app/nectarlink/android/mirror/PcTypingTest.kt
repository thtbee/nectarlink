// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Text the PC types on the phone's screen (#1249): which path takes it first, and the fallback. */
class PcTypingTest {

    @Test
    fun `input method words, emoji and accents go to Assist first while it runs`() {
        assertTrue(PcTyping.assistFirst("你好", assistRunning = true))
        assertTrue(PcTyping.assistFirst("こんにちは", assistRunning = true))
        assertTrue(PcTyping.assistFirst("é", assistRunning = true))
        assertTrue(PcTyping.assistFirst("😀", assistRunning = true))
        assertTrue(PcTyping.assistFirst("a你", assistRunning = true))
    }

    @Test
    fun `plain letters, digits and signs stay keys for the helper`() {
        assertFalse(PcTyping.assistFirst("a", assistRunning = true))
        assertFalse(PcTyping.assistFirst("1", assistRunning = true))
        assertFalse(PcTyping.assistFirst(" ", assistRunning = true))
        assertFalse(PcTyping.assistFirst("hello, world", assistRunning = true))
    }

    @Test
    fun `without Assist everything goes to the helper`() {
        assertFalse(PcTyping.assistFirst("你好", assistRunning = false))
        assertFalse(PcTyping.assistFirst("a", assistRunning = false))
    }

    @Test
    fun `text Assist wrote isn't pasted again`() {
        var pasted = 0
        assertTrue(PcTyping.writeOr({ true }) { pasted++ })
        assertEquals(0, pasted)
    }

    @Test
    fun `text no field took is pasted by the helper instead of lost`() {
        var pasted = 0
        assertFalse(PcTyping.writeOr({ false }) { pasted++ })
        assertEquals(1, pasted)
    }
}
