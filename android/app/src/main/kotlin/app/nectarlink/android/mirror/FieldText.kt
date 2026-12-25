// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

import android.view.accessibility.AccessibilityNodeInfo

/**
 * The text really in a focused text field, without its placeholder (#1454).
 *
 * An empty field may report its placeholder ("Message") as its text. A plain
 * TextView says so with `isShowingHintText`, but some apps draw their own
 * placeholder and put it in the text with no flag: Telegram's message box does.
 * Typing after it would keep the placeholder in the field.
 */
internal object FieldText {
    /**
     * Whether a field's [text] is only its placeholder, so the field is empty.
     *
     * - [showingHint]: the field says it shows its hint.
     * - [navigable] false: a TextView with real text always lets a screen reader
     *   move through it and select it (a cursor, ACTION_SET_SELECTION, movement
     *   granularities). Text with none of these isn't in the field.
     * - [text] equals [hint], trimmed, while the cursor sits at the start or is
     *   unknown. A field the user typed the hint's words into has the cursor
     *   after them. Real text equal to the hint with the cursor moved to its
     *   start still reads as empty: an accepted edge case.
     */
    fun isPlaceholder(
        text: CharSequence?,
        hint: CharSequence?,
        showingHint: Boolean,
        navigable: Boolean,
        selectionStart: Int,
        selectionEnd: Int,
    ): Boolean {
        if (showingHint) return true
        if (text.isNullOrEmpty()) return false
        if (!navigable) return true
        val shownHint = hint?.toString()?.trim().orEmpty()
        return shownHint.isNotEmpty() && text.toString().trim() == shownHint &&
            selectionStart <= 0 && selectionEnd <= 0
    }

    /** [text], or nothing when it's only the placeholder (see [isPlaceholder]). */
    fun of(
        text: CharSequence?,
        hint: CharSequence?,
        showingHint: Boolean,
        navigable: Boolean,
        selectionStart: Int,
        selectionEnd: Int,
    ): String =
        if (isPlaceholder(text, hint, showingHint, navigable, selectionStart, selectionEnd)) ""
        else text?.toString().orEmpty()
}

/** The text in this field, without its placeholder ([FieldText]). */
internal fun AccessibilityNodeInfo.fieldText(): String = FieldText.of(
    text = text,
    hint = hintText,
    showingHint = isShowingHintText,
    navigable = textSelectionStart >= 0 || movementGranularities != 0 ||
        actionList.any { it.id == AccessibilityNodeInfo.ACTION_SET_SELECTION },
    selectionStart = textSelectionStart,
    selectionEnd = textSelectionEnd,
)
