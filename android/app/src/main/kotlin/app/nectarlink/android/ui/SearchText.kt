// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.ui

import java.text.Normalizer

/**
 * [text] as search compares it: small letters without their marks, each character still one
 * character, so a place found in it is the same place in [text]. Lowercasing alone turns the
 * Turkish "İ" into an i with a dot of its own, which "i" doesn't match, and leaves "ı" apart from
 * "I"; and nobody types every accent of a name they look for.
 */
internal fun foldForSearch(text: String): String {
    val out = StringBuilder(text.length)
    for (c in text) out.append(fold(c))
    return out.toString()
}

private fun fold(c: Char): Char = when {
    c == 'İ' || c == 'ı' || c == 'I' -> 'i'
    c.code < 0x80 -> c.lowercaseChar()
    // Letters with marks in Latin, Greek and Cyrillic. Others, such as Hangul, are made of parts
    // that aren't marks.
    c.isLetter() && (c.code < 0x530 || c.code in 0x1E00..0x1FFF) -> {
        val base = Normalizer.normalize(c.toString(), Normalizer.Form.NFD).firstOrNull() ?: c
        base.lowercaseChar()
    }
    else -> c.lowercaseChar()
}

/** The words of a search, folded; every one of them has to be found. */
internal fun searchWords(query: String): List<String> =
    foldForSearch(query).split(Regex("\\s+")).filter { it.isNotEmpty() }

/** Whether every word of [query] is somewhere in [texts]. True for an empty search. */
internal fun matchesSearch(query: String, vararg texts: String): Boolean {
    val words = searchWords(query)
    if (words.isEmpty()) return true
    val all = foldForSearch(texts.joinToString("\n"))
    return words.all { it in all }
}
