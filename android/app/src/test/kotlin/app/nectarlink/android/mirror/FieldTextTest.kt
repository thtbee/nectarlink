// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A focused field's text without its placeholder (#1454). */
class FieldTextTest {
    private fun of(
        text: String?,
        hint: String? = null,
        showingHint: Boolean = false,
        navigable: Boolean = true,
        start: Int = text?.length ?: -1,
        end: Int = start,
    ) = FieldText.of(text, hint, showingHint, navigable, start, end)

    @Test
    fun `a field showing its hint is empty`() {
        assertEquals("", of("Message", hint = "Message", showingHint = true, navigable = false, start = -1))
        assertEquals("", of("Message", showingHint = true, navigable = false, start = -1))
    }

    @Test
    fun `a placeholder put in the text with no way to move through it is empty`() {
        // Telegram's message box: the hint as text, no hint flag, no cursor or moves.
        assertEquals("", of("Message", navigable = false, start = -1))
        assertTrue(FieldText.isPlaceholder("Message", null, false, false, -1, -1))
    }

    @Test
    fun `text equal to the hint with the cursor at the start is empty`() {
        assertEquals("", of("Message", hint = "Message", start = 0))
        assertEquals("", of(" Message ", hint = "Message", start = -1))
    }

    @Test
    fun `the hint's words typed by the user stay`() {
        assertEquals("Message", of("Message", hint = "Message"))
        assertEquals("Message", of("Message", hint = "Message", start = 2, end = 7))
    }

    @Test
    fun `the hint comparison is case-sensitive`() {
        assertEquals("message", of("message", hint = "Message", start = 0))
    }

    @Test
    fun `real text stays`() {
        assertEquals("Hello", of("Hello", hint = "Message"))
        assertEquals("Hello", of("Hello", hint = "Message", start = 0))
        assertEquals("Hello", of("Hello"))
    }

    @Test
    fun `an empty field is empty`() {
        assertEquals("", of(null))
        assertEquals("", of("", hint = "Message", navigable = false))
        assertFalse(FieldText.isPlaceholder("", "Message", false, false, -1, -1))
        assertFalse(FieldText.isPlaceholder(null, null, false, false, -1, -1))
    }

    @Test
    fun `a blank hint matches nothing`() {
        assertEquals(" ", of(" ", hint = " ", start = 0))
    }
}
