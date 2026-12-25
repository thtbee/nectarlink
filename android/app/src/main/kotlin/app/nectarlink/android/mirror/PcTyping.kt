// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.mirror

/**
 * How text the PC types on the phone goes in (#1249, #1586). Kept apart from
 * Android so the routing can be tested directly.
 *
 * On the phone's own screen, a single English letter, digit or sign is a key
 * the Elevated helper presses; non-ASCII text (a word from the PC's input
 * method, an emoji, an accented letter) goes through Assist first when it runs,
 * falling back to the helper's clipboard paste.
 *
 * In an app window on a virtual display, Android blocks clipboard reads while
 * the phone is locked, so anything beyond a single printable ASCII key or a
 * newline tries Assist on that window's display first (API 30+, never display
 * 0), falling back to `T` key events for single-line printable ASCII while
 * locked, or to the helper's clipboard paste otherwise.
 */
internal object PcTyping {
    /** How an app window handles incoming text from the PC (#1586). */
    enum class AppWindowTextRoute {
        /** Empty text: nothing to send. */
        IGNORE,
        /** A newline (`\n`, `\r`, `\r\n`): press Enter through the helper. */
        ENTER,
        /** Printable ASCII typed directly as key events (`T`) through the helper. */
        TYPE_KEYS,
        /** Try Assist (`ACTION_SET_TEXT`) on the app window's display first, then [appWindowFallback]. */
        ASSIST_FIRST,
        /** Paste through the helper's clipboard (`B` + `KEYCODE_PASTE`). */
        PASTE,
        /** Paste through the helper's clipboard while locked and log a warning. */
        PASTE_LOCKED_WARN,
    }

    /** How an app window falls back to the helper when Assist didn't take the text (#1586). */
    enum class AppWindowFallback {
        /** Type single-line printable ASCII as `T` key events while locked, avoiding the blocked clipboard. */
        TYPE_KEYS,
        /** Paste through the helper's clipboard (`B` + `KEYCODE_PASTE`). */
        PASTE,
        /** Paste through the helper's clipboard while locked and log why it may not arrive. */
        PASTE_LOCKED_WARN,
    }

    /** Whether Assist writes [text] first, before the helper (phone's own screen). */
    fun assistFirst(text: String, assistRunning: Boolean): Boolean =
        assistRunning && text.any { it.code > 127 }

    /** Whether [text] is a single newline sent as Enter. */
    fun isNewline(text: String): Boolean = text == "\n" || text == "\r" || text == "\r\n"

    /** Whether [text] is a single printable ASCII character (`32..126`). */
    fun isSinglePrintableAscii(text: String): Boolean = text.length == 1 && text[0].code in 32..126

    /** Whether [text] is a non-empty single line of printable ASCII characters (`32..126`). */
    fun isSingleLinePrintableAscii(text: String): Boolean =
        text.isNotEmpty() && text.all { it.code in 32..126 }

    /** Whether Assist can look up the focused field on [display] (virtual display > 0, API 30+). */
    fun supportsDisplayFocus(display: Int, sdkInt: Int): Boolean =
        display > 0 && sdkInt >= 30

    /**
     * Picks the route for [text] typed or pasted into an app window (#1586).
     *
     * Single printable ASCII keys and newlines always go straight to the helper.
     * Anything else tries Assist on the window's display first when Assist is
     * running and Android supports per-display window lookup (API 30+, never
     * display 0); otherwise it uses [appWindowFallback].
     */
    fun appWindowRoute(
        text: String,
        assistRunning: Boolean,
        displayFocusSupported: Boolean,
        phoneLocked: Boolean,
    ): AppWindowTextRoute = when {
        text.isEmpty() -> AppWindowTextRoute.IGNORE
        isNewline(text) -> AppWindowTextRoute.ENTER
        isSinglePrintableAscii(text) -> AppWindowTextRoute.TYPE_KEYS
        assistRunning && displayFocusSupported -> AppWindowTextRoute.ASSIST_FIRST
        else -> when (appWindowFallback(text, phoneLocked)) {
            AppWindowFallback.TYPE_KEYS -> AppWindowTextRoute.TYPE_KEYS
            AppWindowFallback.PASTE -> AppWindowTextRoute.PASTE
            AppWindowFallback.PASTE_LOCKED_WARN -> AppWindowTextRoute.PASTE_LOCKED_WARN
        }
    }

    /**
     * Picks the helper fallback for non-empty, non-newline [text] on an app
     * window when Assist isn't running, isn't supported on this API level, or
     * couldn't write into a focused field on that display (#1586).
     */
    fun appWindowFallback(text: String, phoneLocked: Boolean): AppWindowFallback = when {
        phoneLocked && isSingleLinePrintableAscii(text) -> AppWindowFallback.TYPE_KEYS
        phoneLocked -> AppWindowFallback.PASTE_LOCKED_WARN
        else -> AppWindowFallback.PASTE
    }

    /** Safe log label explaining why [text] could not use ASCII `T` key events (no user text). */
    fun lockedFallbackKind(text: String): String = when {
        text.any { it.code > 127 } -> "non_ascii"
        '\n' in text || '\r' in text -> "multiline"
        else -> "non_printable"
    }

    /** Runs [write] and, when it didn't write, [otherwise]. True if [write] did. */
    inline fun writeOr(write: () -> Boolean, otherwise: () -> Unit): Boolean =
        write().also { wrote -> if (!wrote) otherwise() }
}
