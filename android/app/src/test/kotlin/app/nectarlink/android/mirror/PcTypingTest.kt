// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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

    @Test
    fun `app window ignores empty text and sends newlines as Enter`() {
        for (assist in listOf(false, true)) {
            for (displayFocus in listOf(false, true)) {
                for (locked in listOf(false, true)) {
                    assertEquals(
                        PcTyping.AppWindowTextRoute.IGNORE,
                        PcTyping.appWindowRoute("", assist, displayFocus, locked),
                    )
                    for (nl in listOf("\n", "\r", "\r\n")) {
                        assertEquals(
                            PcTyping.AppWindowTextRoute.ENTER,
                            PcTyping.appWindowRoute(nl, assist, displayFocus, locked),
                        )
                    }
                }
            }
        }
    }

    @Test
    fun `app window keeps single printable ASCII keys on the helper`() {
        for (ch in listOf("a", "Z", "0", " ", "~")) {
            for (assist in listOf(false, true)) {
                for (displayFocus in listOf(false, true)) {
                    for (locked in listOf(false, true)) {
                        assertEquals(
                            PcTyping.AppWindowTextRoute.TYPE_KEYS,
                            PcTyping.appWindowRoute(ch, assist, displayFocus, locked),
                        )
                    }
                }
            }
        }
    }

    @Test
    fun `app window sends non-ASCII text and pastes to Assist first on API 30+`() {
        val inputs = listOf("你好", "中", "é", "😀", "hello, world!", "line1\nline2", "\t")
        for (text in inputs) {
            for (locked in listOf(false, true)) {
                assertEquals(
                    PcTyping.AppWindowTextRoute.ASSIST_FIRST,
                    PcTyping.appWindowRoute(
                        text = text,
                        assistRunning = true,
                        displayFocusSupported = true,
                        phoneLocked = locked,
                    ),
                )
            }
        }
    }

    @Test
    fun `app window types single-line printable ASCII as keys when locked and Assist cannot take it`() {
        for (text in listOf("hello, world!", "123456", "  spaced  ", "https://example.com/?a=1&b=2")) {
            assertEquals(
                PcTyping.AppWindowTextRoute.TYPE_KEYS,
                PcTyping.appWindowRoute(text, assistRunning = false, displayFocusSupported = true, phoneLocked = true),
            )
            assertEquals(
                PcTyping.AppWindowTextRoute.TYPE_KEYS,
                PcTyping.appWindowRoute(text, assistRunning = true, displayFocusSupported = false, phoneLocked = true),
            )
            assertEquals(
                PcTyping.AppWindowFallback.TYPE_KEYS,
                PcTyping.appWindowFallback(text, phoneLocked = true),
            )
        }
    }

    @Test
    fun `app window warns on clipboard fallback while locked when text cannot go as ASCII keys`() {
        for (text in listOf("你好", "中", "é", "😀", "hello 你好", "line1\nline2", "a\r\nb", "\t", "a\tb")) {
            assertEquals(
                PcTyping.AppWindowTextRoute.PASTE_LOCKED_WARN,
                PcTyping.appWindowRoute(text, assistRunning = false, displayFocusSupported = true, phoneLocked = true),
            )
            assertEquals(
                PcTyping.AppWindowTextRoute.PASTE_LOCKED_WARN,
                PcTyping.appWindowRoute(text, assistRunning = true, displayFocusSupported = false, phoneLocked = true),
            )
            assertEquals(
                PcTyping.AppWindowFallback.PASTE_LOCKED_WARN,
                PcTyping.appWindowFallback(text, phoneLocked = true),
            )
        }
    }

    @Test
    fun `app window falls back to plain clipboard paste while unlocked`() {
        for (text in listOf("你好", "hello, world!", "line1\nline2", "\t")) {
            assertEquals(
                PcTyping.AppWindowTextRoute.PASTE,
                PcTyping.appWindowRoute(text, assistRunning = false, displayFocusSupported = true, phoneLocked = false),
            )
            assertEquals(
                PcTyping.AppWindowTextRoute.PASTE,
                PcTyping.appWindowRoute(text, assistRunning = true, displayFocusSupported = false, phoneLocked = false),
            )
            assertEquals(
                PcTyping.AppWindowFallback.PASTE,
                PcTyping.appWindowFallback(text, phoneLocked = false),
            )
        }
    }

    @Test
    fun `display focus check requires virtual display above 0 and API 30+`() {
        assertFalse(PcTyping.supportsDisplayFocus(display = 0, sdkInt = 35))
        assertFalse(PcTyping.supportsDisplayFocus(display = -1, sdkInt = 35))
        assertFalse(PcTyping.supportsDisplayFocus(display = 2, sdkInt = 29))
        assertTrue(PcTyping.supportsDisplayFocus(display = 1, sdkInt = 30))
        assertTrue(PcTyping.supportsDisplayFocus(display = 5, sdkInt = 35))
    }

    @Test
    fun `single-line printable ASCII check respects boundaries`() {
        assertTrue(PcTyping.isSingleLinePrintableAscii(" "))
        assertTrue(PcTyping.isSingleLinePrintableAscii("~"))
        assertTrue(PcTyping.isSingleLinePrintableAscii("hello world 123!"))
        assertFalse(PcTyping.isSingleLinePrintableAscii(""))
        assertFalse(PcTyping.isSingleLinePrintableAscii("\u001f"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("\u007f"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("a\nb"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("a\rb"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("a\tb"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("café"))
        assertFalse(PcTyping.isSingleLinePrintableAscii("你好"))
    }

    @Test
    fun `locked fallback kind categorizes text without leaking content`() {
        assertEquals("non_ascii", PcTyping.lockedFallbackKind("你好"))
        assertEquals("non_ascii", PcTyping.lockedFallbackKind("a\n你"))
        assertEquals("non_ascii", PcTyping.lockedFallbackKind("😀"))
        assertEquals("multiline", PcTyping.lockedFallbackKind("line1\nline2"))
        assertEquals("multiline", PcTyping.lockedFallbackKind("line1\rline2"))
        assertEquals("non_printable", PcTyping.lockedFallbackKind("\t"))
        assertEquals("non_printable", PcTyping.lockedFallbackKind("a\u0007b"))
    }
}
