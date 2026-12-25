// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
package app.nectarlink.android.clipboard

import android.text.Html
import android.text.Spanned
import android.text.style.CharacterStyle

/**
 * Copied text with its styles as HTML, or null when it has none.
 *
 * Also null when Android can't write the styles: another app's text may carry
 * a style with nothing in it, and some versions of [Html.toHtml] throw on that
 * (#1661). The plain text is still sent then.
 */
internal fun styledHtml(
    text: CharSequence?,
    toHtml: (Spanned) -> String = { Html.toHtml(it, Html.TO_HTML_PARAGRAPH_LINES_CONSECUTIVE) },
): String? {
    if (text !is Spanned) return null
    return runCatching {
        if (text.getSpans(0, text.length, CharacterStyle::class.java).isEmpty()) return null
        toHtml(text).takeIf(String::isNotBlank)
    }.getOrNull()
}
