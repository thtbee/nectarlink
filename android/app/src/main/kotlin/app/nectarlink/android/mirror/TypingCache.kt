// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * What Assist last typed into a text field, for the moment after a change
 * when the field still reports its old text (a refreshed node can lag
 * ACTION_SET_TEXT by a few hundred milliseconds, and typing from the old text
 * would drop the letter just typed).
 *
 * It belongs to one field and is trusted only while that field shows a text
 * this burst of typing started from or put there. Any other text means
 * something else changed the field (the app cleared a sent message, the
 * helper typed a letter, someone typed on the phone), so the field's own text
 * wins and the cache is dropped. [field] is anything that tells fields apart
 * (an AccessibilityNodeInfo compares by window and node id).
 */
internal class TypingCache(private val freshMs: Long = FRESH_MS) {
    private var field: Any? = null
    private var text: String? = null
    private var cursor = 0
    private var at = 0L

    /** The texts of this burst, oldest first: where it started and each edit since. */
    private val burst = ArrayDeque<String>()

    /** Forgets it all: focus moved, the field was sent, or another path typed. */
    fun clear() {
        field = null
        text = null
        cursor = 0
        at = 0L
        burst.clear()
    }

    /** The text a field was left with, and its cursor. */
    data class Typed(val text: String, val cursor: Int)

    /**
     * The text and cursor to edit from when [field] only lags behind what was
     * typed into it, or null to take the field's own [rawText]. Drops the
     * cache when the field or its text says it no longer applies.
     */
    fun lagging(field: Any, rawText: String, now: Long): Typed? {
        val cached = text ?: return null
        if (field != this.field) {
            clear()
            return null
        }
        if (rawText == cached) return null
        if (now - at >= freshMs || rawText !in burst) {
            clear()
            return null
        }
        return Typed(cached, cursor)
    }

    /**
     * The cursor left by the last edit, for a [field] that shows exactly that
     * edit's text but no selection yet (some report 0 or -1 for a moment).
     */
    fun cursorFor(field: Any, rawText: String): Int? =
        cursor.takeIf { field == this.field && rawText == text && it > 0 }

    /**
     * Notes an edit of [field] from [before] to [after] with the cursor at
     * [cursor]. It continues the burst when it started from the cached text.
     */
    fun remember(field: Any, before: String, after: String, cursor: Int, now: Long) {
        if (field != this.field || before != text) {
            burst.clear()
            burst.addLast(before)
        }
        this.field = field
        burst.addLast(after)
        while (burst.size > MAX_BURST) burst.removeFirst()
        text = after
        this.cursor = cursor
        at = now
    }

    companion object {
        const val FRESH_MS = 350L

        /** Enough for the lag at any typing speed; old texts are let go. */
        const val MAX_BURST = 8
    }
}
