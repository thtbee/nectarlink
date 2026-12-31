// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui.remote

/**
 * What changed in the phone's typing field, as keys for the PC: delete
 * [backspaces] characters at the cursor, then type [added]. The field keeps
 * what was typed so the keyboard can autocorrect and stay on its symbols
 * page; a word it corrects ("teh" to "the") comes out as backspaces and the
 * new word.
 */
internal data class TypingDiff(val backspaces: Int, val added: String)

/**
 * What [text] in the phone's typing field is on the PC, character for character, so each
 * Backspace deletes there what was deleted here: a line break is one press of Enter, whichever
 * way it's written, a tab is a space, and other control characters never go over.
 */
internal fun typedOnPc(text: String): String {
    if (text.none { it.isISOControl() }) return text
    return text.replace("\r\n", "\n").replace('\r', '\n').replace('\t', ' ')
        .filter { it == '\n' || !it.isISOControl() }
}

/** Types [added] ([typedOnPc]) with [type] a line at a time, and presses [enter] for each line break. */
internal inline fun typeLines(added: String, type: (String) -> Unit, enter: () -> Unit) {
    added.split('\n').forEachIndexed { i, line ->
        if (i > 0) enter()
        if (line.isNotEmpty()) type(line)
    }
}

internal fun typingDiff(old: String, new: String): TypingDiff {
    var same = 0
    val shorter = minOf(old.length, new.length)
    while (same < shorter && old[same] == new[same]) same++
    // Never split an emoji (or any character outside the BMP) in two.
    if (same > 0 && Character.isHighSurrogate(old[same - 1]) && same < old.length) same--
    val removed = old.substring(same)
    return TypingDiff(
        backspaces = removed.codePointCount(0, removed.length),
        added = new.substring(same),
    )
}
