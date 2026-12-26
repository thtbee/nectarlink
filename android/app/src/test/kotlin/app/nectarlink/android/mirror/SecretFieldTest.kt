// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Assist typing into a password field, which shows dots or nothing, never the password. */
class SecretFieldTest {
    private val password = "password field"
    private val pin = "PIN field"

    private fun type(typed: String): (String, Int, Int) -> SecretField.Typed? =
        { text, start, end -> SecretField.Typed(text.replaceRange(start, end, typed), start + typed.length) }

    private val backspace: (String, Int, Int) -> SecretField.Typed? = { text, start, end ->
        if (start != end) SecretField.Typed(text.removeRange(start, end), start)
        else if (start > 0) SecretField.Typed(text.removeRange(start - 1, start), start - 1)
        else null
    }

    private val left: (String, Int, Int) -> SecretField.Typed? = { text, start, _ ->
        SecretField.Typed(text, (start - 1).coerceAtLeast(0))
    }

    /** The text [edit] says to write, or null when it writes nothing. */
    private fun SecretField.Edit.written(): String? = (this as? SecretField.Edit.Write)?.typed?.text

    /** A field that has caught up: one dot per character, cursor at the end. */
    private fun SecretField.typeCaughtUp(field: Any, dots: Int, typed: String, now: Long): SecretField.Edit =
        edit(field, dots, dots, dots, now, type(typed))

    @Test
    fun `typing into an empty field types the password, not dots`() {
        val secret = SecretField()
        assertEquals("a", secret.typeCaughtUp(password, 0, "a", now = 0).written())
        assertEquals("ab", secret.typeCaughtUp(password, 1, "b", now = 1_000).written())
        assertEquals("abc", secret.typeCaughtUp(password, 2, "c", now = 2_000).written())
    }

    @Test
    fun `Backspace at the end removes the last character`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertEquals("ab", secret.edit(password, 3, 3, 3, now = 100, backspace).written())
    }

    @Test
    fun `fast typing goes on from our text while the field still shows an earlier length`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "a", now = 0)
        // The field still shows nothing, then one dot, with no selection yet.
        assertEquals("ab", secret.edit(password, 0, 0, 0, now = 50, type("b")).written())
        assertEquals("abc", secret.edit(password, 1, 0, 0, now = 100, type("c")).written())
    }

    @Test
    fun `a field that reports no text for a password still gets the whole password`() {
        val secret = SecretField()
        // Every key, long apart: the field says it's empty with no selection.
        assertEquals("p", secret.edit(password, 0, -1, -1, now = 0, type("p")).written())
        assertEquals("pw", secret.edit(password, 0, -1, -1, now = 5_000, type("w")).written())
        assertEquals("pwd", secret.edit(password, 0, -1, -1, now = 10_000, type("d")).written())
        assertEquals("pw", secret.edit(password, 0, -1, -1, now = 15_000, backspace).written())
    }

    @Test
    fun `the cursor the field reports is used once it has caught up`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        // Moved between a and b on the phone; the field shows the same length.
        assertEquals("aXbc", secret.edit(password, 3, 1, 1, now = 2_000, type("X")).written())
    }

    @Test
    fun `a field whose length changed behind it skips a key in the middle`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        // Autofill put eight characters there long after.
        assertEquals(SecretField.Edit.Skipped, secret.edit(password, 8, 8, 8, now = 5_000, type("d")))
        assertFalse(secret.holding)
        // And the next key too: nothing of ours is known for it.
        assertEquals(SecretField.Edit.Skipped, secret.edit(password, 8, 8, 8, now = 5_100, type("e")))
    }

    @Test
    fun `text Assist didn't type is replaced only when all of it is selected`() {
        val secret = SecretField()
        assertEquals("new", secret.edit(password, 6, 0, 6, now = 0, type("new")).written())
        // And typing goes on from there.
        assertEquals("new!", secret.typeCaughtUp(password, 3, "!", now = 100).written())
    }

    @Test
    fun `Backspace over all of an unknown text empties the field`() {
        val secret = SecretField()
        val edit = secret.edit(password, 6, 0, 6, now = 0, backspace)
        assertEquals("", edit.written())
        assertTrue((edit as SecretField.Edit.Write).setText)
    }

    @Test
    fun `a cursor move in an unknown text is skipped, it would write the dots back`() {
        val secret = SecretField()
        assertEquals(SecretField.Edit.Skipped, secret.edit(password, 6, 0, 6, now = 0, left))
    }

    @Test
    fun `an edit that changes nothing writes nothing`() {
        val secret = SecretField()
        assertEquals(SecretField.Edit.Unchanged, secret.edit(password, 0, 0, 0, now = 0, backspace))
    }

    @Test
    fun `a cursor move in our own text moves only the cursor`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        val edit = secret.edit(password, 3, 3, 3, now = 100, left) as SecretField.Edit.Write
        assertFalse(edit.setText)
        assertEquals(2, edit.typed.cursor)
        // The next letter lands where the cursor went, even with no selection reported.
        assertEquals("abXc", secret.edit(password, 3, 0, 0, now = 200, type("X")).written())
    }

    @Test
    fun `a different field starts fresh`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertEquals("1", secret.typeCaughtUp(pin, 0, "1", now = 100).written())
        // Back to the first field, which now holds text this one didn't type.
        assertEquals(SecretField.Edit.Skipped, secret.typeCaughtUp(password, 3, "d", now = 200))
    }

    @Test
    fun `clear forgets the text`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        secret.clear()
        assertFalse(secret.holding)
        assertEquals(SecretField.Edit.Skipped, secret.typeCaughtUp(password, 3, "d", now = 100))
    }

    @Test
    fun `a field that shows dots and was emptied on the phone starts afresh`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "a", now = 0)
        assertEquals("ab", secret.typeCaughtUp(password, 1, "b", now = 2_000).written())
        // Wrong password: the app empties the box; the next key is a new password.
        assertEquals("c", secret.edit(password, 0, 0, 0, now = 10_000, type("c")).written())
        assertEquals("cd", secret.typeCaughtUp(password, 1, "d", now = 12_000).written())
    }

    @Test
    fun `a field that shows dots and still shows none a moment after typing is only lagging`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "a", now = 0)
        secret.typeCaughtUp(password, 1, "b", now = 2_000)
        assertEquals("abc", secret.edit(password, 0, 0, 0, now = 2_050, type("c")).written())
    }

    @Test
    fun `the password is forgotten a while after the last key`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertFalse(secret.expire(SecretField.IDLE_MS - 1))
        assertTrue(secret.isFor(password))
        assertTrue(secret.expire(SecretField.IDLE_MS))
        assertFalse(secret.holding)
        // A key that comes later can't use it.
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertEquals(SecretField.Edit.Skipped, secret.typeCaughtUp(password, 3, "d", now = SecretField.IDLE_MS + 1))
    }

    @Test
    fun `a selection from the start the field reports is used`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertEquals("X", secret.edit(password, 3, 0, 3, now = 2_000, type("X")).written())
        secret.typeCaughtUp(password, 1, "yz", now = 4_000)
        assertEquals("Q", secret.edit(password, 3, 0, 3, now = 6_000, type("Q")).written())
    }

    @Test
    fun `select all works in a field that reports no text`() {
        val secret = SecretField()
        secret.edit(password, 0, -1, -1, now = 0, type("pwd"))
        assertEquals(3, secret.selectAll(password, now = 100))
        val emptied = secret.edit(password, 0, -1, -1, now = 200, backspace) as SecretField.Edit.Write
        assertEquals("", emptied.typed.text)
        assertTrue(emptied.setText)
        assertEquals("n", secret.edit(password, 0, -1, -1, now = 300, type("n")).written())
    }

    @Test
    fun `select all in a field Assist didn't type into leaves it to the field`() {
        val secret = SecretField()
        assertEquals(null, secret.selectAll(password, now = 0))
        secret.typeCaughtUp(password, 0, "abc", now = 0)
        assertEquals(null, secret.selectAll(pin, now = 100))
    }

    @Test
    fun `what is typed is never printed`() {
        val typed = SecretField.Typed("hunter2", 7)
        assertFalse(typed.toString().contains("hunter2"))
        val secret = SecretField()
        val edit = secret.typeCaughtUp(password, 0, "hunter2", now = 0)
        assertFalse(edit.toString().contains("hunter2"))
    }

    @Test
    fun `an old length long after the burst is not trusted`() {
        val secret = SecretField()
        secret.typeCaughtUp(password, 0, "ab", now = 0)
        secret.typeCaughtUp(password, 2, "c", now = 100)
        // Two dots five seconds later: something else removed a character.
        assertEquals(SecretField.Edit.Skipped, secret.typeCaughtUp(password, 2, "d", now = 5_000))
    }
}
