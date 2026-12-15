// SPDX-License-Identifier: GPL-3.0-or-later
package app.nectarlink.android.mirror

/**
 * How text the PC types on the phone's own screen goes in (#1249). Kept apart
 * from Android so the routing can be tested directly.
 *
 * A single English letter, digit or sign is a key the Elevated helper presses.
 * Anything else (a word from the PC's input method, an emoji, an accented
 * letter) Assist writes into the focused field when it runs, which keeps its
 * typing cache right. Where it can't, because it sees no field or the field
 * doesn't take the text, the helper pastes it, as it does with Assist off.
 */
internal object PcTyping {
    /** Whether Assist writes [text] first, before the helper. */
    fun assistFirst(text: String, assistRunning: Boolean): Boolean =
        assistRunning && text.any { it.code > 127 }

    /** Runs [write] and, when it didn't write, [otherwise]. True if [write] did. */
    inline fun writeOr(write: () -> Boolean, otherwise: () -> Unit): Boolean =
        write().also { wrote -> if (!wrote) otherwise() }
}
