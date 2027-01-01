// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.core

/**
 * This text with U+FFFD (�) for each half of an emoji that lost its other half, as apps that cut
 * text by its length leave them. The core takes only whole text and throws for the rest. Text
 * without halves is returned as it is.
 */
internal fun String.whole(): String {
    var fixed: StringBuilder? = null
    var at = 0
    while (at < length) {
        val pair = this[at].isHighSurrogate() && at + 1 < length && this[at + 1].isLowSurrogate()
        if (!pair && this[at].isSurrogate()) {
            val text = fixed ?: StringBuilder(this)
            text.setCharAt(at, '\uFFFD')
            fixed = text
        }
        at += if (pair) 2 else 1
    }
    return fixed?.toString() ?: this
}
