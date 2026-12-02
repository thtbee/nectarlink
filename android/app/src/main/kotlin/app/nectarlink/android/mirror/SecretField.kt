// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

/**
 * What Assist typed into a password field, because the field itself won't say:
 * a password field reports its shown text (a dot for each character, maybe
 * the last one visible), or nothing at all, never the password. Editing from
 * that text would write the dots back as the password.
 *
 * So Assist keeps the text it put in the field itself, and edits only while
 * the field still looks like it holds that text (same field, same length, or
 * a length this burst of typing left a moment ago while the field catches up).
 * When the field holds text Assist didn't type (autofill, typed on the phone,
 * the app changed it), only an edit that replaces the whole selection-wide
 * text goes through, like typing after Select all; other keys are skipped.
 *
 * Privacy: this is the password typed from the PC, so it lives only in the
 * service's memory, on the main thread, while that field has focus. It's
 * cleared with the typing cache (a tap, a key outside the field, Send, the
 * helper typing), when focus moves to another field, the screen turns off and
 * the service stops. It's never logged, stored or sent anywhere.
 */
internal class SecretField(private val freshMs: Long = FRESH_MS) {
    private var field: Any? = null
    private var text: String? = null
    private var cursor = 0
    private var at = 0L

    /** Lengths this burst left the field with, for a field that still lags behind. */
    private val lengths = ArrayDeque<Int>()

    /** Forgets the text: focus moved, the field was sent, or another path typed. */
    fun clear() {
        field = null
        text = null
        cursor = 0
        at = 0L
        lengths.clear()
    }

    /** Whether it holds a text for some field (for tests). */
    val holding: Boolean get() = text != null

    /** The field's new text and cursor. */
    data class Typed(val text: String, val cursor: Int)

    /**
     * Edits [field], which shows [shownLength] characters with the selection
     * [selStart]..[selEnd] (as the node reports them, possibly -1), through
     * [change] (text, selection start, selection end to the new text and cursor,
     * or null for no change). Returns what to put in the field, or null to
     * leave it alone: [change] had nothing to do, or the field's text isn't
     * known and the edit would need it.
     */
    fun edit(
        field: Any,
        shownLength: Int,
        selStart: Int,
        selEnd: Int,
        now: Long,
        change: (String, Int, Int) -> Typed?,
    ): Edit {
        if (field != this.field) clear()
        val known = text
        if (known != null && trusts(known, shownLength, now)) {
            val caughtUp = shownLength == known.length
            val start: Int
            val end: Int
            if (caughtUp && selStart in 0..known.length && selEnd in selStart..known.length &&
                !(selStart <= 0 && cursor > 0)
            ) {
                start = selStart
                end = selEnd
            } else {
                // The field lags or reports no selection: our own cursor.
                start = cursor.coerceIn(0, known.length)
                end = start
            }
            val result = change(known, start, end) ?: return Edit.Unchanged
            remember(field, result, now)
            return Edit.Write(result, result.text != known)
        }
        if (shownLength <= 0) {
            // An empty field that holds nothing of ours: a fresh start.
            val result = change("", 0, 0) ?: return Edit.Unchanged
            begin(field, 0)
            remember(field, result, now)
            return Edit.Write(result, result.text.isNotEmpty())
        }
        // Unknown text. Only an edit over all of it can be done without it:
        // run it on stand-in characters and keep it only if none are left.
        if (selStart == 0 && selEnd == shownLength) {
            val unknown = UNKNOWN.toString().repeat(shownLength)
            val result = change(unknown, 0, shownLength)
            if (result != null && UNKNOWN !in result.text) {
                begin(field, shownLength)
                remember(field, result, now)
                return Edit.Write(result, true)
            }
        }
        clear()
        return Edit.Skipped
    }

    /** What [edit] decided. */
    sealed interface Edit {
        /** Put [typed] in the field; [setText] false when only the cursor moves. */
        data class Write(val typed: Typed, val setText: Boolean) : Edit

        /** The edit changes nothing (Backspace at the start, say). */
        data object Unchanged : Edit

        /** The field holds text Assist didn't type and the edit needs it. */
        data object Skipped : Edit
    }

    private fun trusts(known: String, shownLength: Int, now: Long): Boolean {
        if (shownLength == known.length) return true
        // Some fields report no text for a password at all. Ours, same field,
        // nothing cleared it since: keep typing from what we put there.
        if (shownLength == 0) return true
        // The field still shows an earlier edit of this burst.
        return now - at < freshMs && shownLength in lengths
    }

    private fun begin(field: Any, length: Int) {
        clear()
        this.field = field
        lengths.addLast(length)
    }

    private fun remember(field: Any, result: Typed, now: Long) {
        this.field = field
        text = result.text
        cursor = result.cursor.coerceIn(0, result.text.length)
        at = now
        lengths.addLast(result.text.length)
        while (lengths.size > MAX_BURST) lengths.removeFirst()
    }

    companion object {
        /** Longer than TypingCache's: a lagging length is all there is to go on. */
        const val FRESH_MS = 1_000L

        const val MAX_BURST = 8

        /** Stands in for a character Assist can't read; a PC never types it. */
        private const val UNKNOWN = '\u0000'
    }
}
