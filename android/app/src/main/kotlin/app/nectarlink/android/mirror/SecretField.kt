// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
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
 * A field that never shows a length is taken to hold that text; one that has
 * shown lengths and now shows none was emptied. When the field holds text
 * Assist didn't type (autofill, typed on the phone, the app changed it), only
 * an edit over all of it goes through, like typing after Select all; other
 * keys are skipped.
 *
 * Privacy: this is the password typed from the PC, so it lives only in the
 * service's memory, on the main thread, while that field has focus and for no
 * more than [IDLE_MS] after the last key. It's cleared with the typing cache
 * (a tap, a key outside the field, Send, the helper typing), when focus moves
 * to another field or window, the PC stops mirroring or typing, the screen
 * turns off and the service stops. It's never logged, stored or sent anywhere.
 */
internal class SecretField(private val freshMs: Long = FRESH_MS, private val idleMs: Long = IDLE_MS) {
    private var field: Any? = null
    private var text: String? = null
    private var cursor = 0

    /** Where a Select all made here starts (0), or -1: the field may not report one. */
    private var anchor = -1
    private var at = 0L

    /** Whether [field] has shown a length: then showing none means it's empty. */
    private var sawLength = false

    /** Lengths this burst left the field with, for a field that still lags behind. */
    private val lengths = ArrayDeque<Int>()

    /** Forgets it all: focus moved, the field was sent, or another path typed. */
    fun clear() {
        field = null
        sawLength = false
        forgetText()
    }

    private fun forgetText() {
        text = null
        cursor = 0
        anchor = -1
        at = 0L
        lengths.clear()
    }

    /** Whether it holds a text for some field. */
    val holding: Boolean get() = text != null

    /** Whether it holds the text of [field]. */
    fun isFor(field: Any): Boolean = text != null && field == this.field

    /** Forgets the text once nothing was typed for [idleMs]. Whether it did. */
    fun expire(now: Long): Boolean {
        if (text == null || now - at < idleMs) return false
        clear()
        return true
    }

    /**
     * Select all in [field]: the length to select, or null when Assist doesn't
     * know the field's text (then the field's own length is all there is).
     */
    fun selectAll(field: Any, now: Long): Int? {
        expire(now)
        val known = text?.takeIf { field == this.field } ?: return null
        anchor = 0
        cursor = known.length
        at = now
        return known.length
    }

    /** The field's new text and cursor. Never printed: it's a password. */
    data class Typed(val text: String, val cursor: Int) {
        override fun toString(): String = "Typed(${text.length} characters, cursor $cursor)"
    }

    /**
     * Edits [field], which shows [shownLength] characters with the selection
     * [selStart]..[selEnd] (as the node reports them, possibly -1), through
     * [change] (text, selection start, selection end to the new text and cursor,
     * or null for no change). Says what to put in the field, or to leave it
     * alone: [change] had nothing to do, or the field's text isn't known and
     * the edit would need it.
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
        expire(now)
        this.field = field
        val known = text
        val trusted = known != null && trusts(known, shownLength, now)
        if (shownLength > 0) sawLength = true
        if (known != null && trusted) {
            val caughtUp = shownLength == known.length
            val start: Int
            val end: Int
            if (anchor >= 0) {
                // Select all made here, which the field may not show.
                start = anchor.coerceIn(0, known.length)
                end = cursor.coerceIn(start, known.length)
            } else if (caughtUp && selStart in 0..known.length && selEnd in selStart..known.length &&
                !(selStart == 0 && selEnd == 0 && cursor > 0)
            ) {
                start = selStart
                end = selEnd
            } else {
                // The field lags or reports no selection: our own cursor.
                start = cursor.coerceIn(0, known.length)
                end = start
            }
            val result = change(known, start, end) ?: return Edit.Unchanged
            remember(result, now)
            return Edit.Write(result, result.text != known)
        }
        if (shownLength <= 0) {
            // An empty field that holds nothing of ours: a fresh start.
            val result = change("", 0, 0) ?: return Edit.Unchanged
            begin(0)
            remember(result, now)
            return Edit.Write(result, result.text.isNotEmpty() || known != null)
        }
        // Unknown text. Only an edit over all of it can be done without it:
        // run it on stand-in characters and keep it only if none are left.
        if (selStart == 0 && selEnd == shownLength) {
            val unknown = UNKNOWN.toString().repeat(shownLength)
            val result = change(unknown, 0, shownLength)
            if (result != null && UNKNOWN !in result.text) {
                begin(shownLength)
                remember(result, now)
                return Edit.Write(result, true)
            }
        }
        forgetText()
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
        // The field still shows an earlier edit of this burst.
        if (now - at < freshMs && shownLength in lengths) return true
        // Some fields report no text for a password at all: ours, same field,
        // nothing cleared it since. Not one that has shown lengths: emptied.
        return shownLength == 0 && !sawLength
    }

    private fun begin(length: Int) {
        forgetText()
        lengths.addLast(length)
    }

    private fun remember(result: Typed, now: Long) {
        text = result.text
        cursor = result.cursor.coerceIn(0, result.text.length)
        anchor = -1
        at = now
        lengths.addLast(result.text.length)
        while (lengths.size > MAX_BURST) lengths.removeFirst()
    }

    companion object {
        /** Longer than TypingCache's: a lagging length is all there is to go on. */
        const val FRESH_MS = 1_000L

        /** How long a password typed from the PC is kept after its last key. */
        const val IDLE_MS = 60_000L

        const val MAX_BURST = 8

        /** Stands in for a character Assist can't read; a PC never types it. */
        private const val UNKNOWN = '\u0000'
    }
}
